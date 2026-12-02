//! TEFKernel modloader ABI v1.
// 加载器用 `static mut` 保存内核函数指针表和注册表，Rust 2024 的 static_mut_refs 因此报警。
// 这些都是单线程启动期写入、之后只读的表；改成 interior mutability 是大工程，暂时允许，见 ROADMAP 的债务项。
#![allow(static_mut_refs)]
#[cfg(not(target_os = "android"))]
use libloading::Library;
use rustloader_sdk::{
    RawContext, RawContextV10, RawContextV11, RawContextV12, RawContextV13, RawContextV14,
    RawContextV15, RawContextV16, RawContextV17, RawContextV18, RawContextV19, RawContextV20,
    RawContextV21, RawContextV22, RawContextV23, RawContextV24, RawContextV25, RawContextV5,
    RawContextV6, RawContextV7, RawContextV8, RawContextV9, ABI_VERSION,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    env::consts::{ARCH, DLL_EXTENSION, DLL_PREFIX, OS},
    ffi::{c_char, c_int, c_void, CStr, CString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    ptr,
    sync::{Mutex, OnceLock},
};

mod audio;
mod config;
mod items;
mod layout;
#[cfg(target_os = "android")]
mod memdl;
mod npc;
mod recipes;
mod weapon;

#[cfg(target_os = "android")]
use memdl::Library;

const OK: c_int = 0;
const ERROR: c_int = -1;
const INVALID: c_int = -2;
const MISSING: c_int = -3;

#[repr(C)]
struct Manifest {
    path: *const c_char,
    mod_id: *const c_char,
    private_dir: *const c_char,
    logs_dir: *const c_char,
}

#[repr(C)]
struct MultiplayerInfo {
    mod_id: *const c_char,
    is_multiplayer_safe: c_int,
    version_code: c_int,
    version: *const c_char,
}

#[repr(C)]
struct LoaderInfo {
    pkg_id: *const c_char,
    version_code: c_int,
    version: *const c_char,
    api_version: c_int,
    plugin_dependencies_sizes: c_int,
    plugin_dependencies: *const *const c_char,
}

// The pointed-to strings are immutable and static.
unsafe impl Sync for LoaderInfo {}

type ModOperation = unsafe extern "C" fn(*mut Manifest) -> c_int;

#[repr(C)]
pub struct LoaderOps {
    load_mod: ModOperation,
    unload_mod: ModOperation,
    reload_mod: Option<ModOperation>,
    init_mod: ModOperation,
    get_multiplayer_info: unsafe extern "C" fn(*mut Manifest) -> *const MultiplayerInfo,
    init_ml: extern "C" fn(*mut c_void) -> c_int,
    cleanup_ml: extern "C" fn(*mut c_void) -> c_int,
    get_info: extern "C" fn() -> *const LoaderInfo,
}

type Init = unsafe extern "C" fn(*const RawContext) -> c_int;
type Cleanup = unsafe extern "C" fn(*const RawContext);

#[derive(Deserialize)]
struct Config {
    lib_name: String,
    version: String,
    version_code: c_int,
    api_version: c_int,
    #[serde(default)]
    multiplayer_safe: bool,
    #[serde(default = "default_hot_reload")]
    hot_reload: bool,
}

fn default_hot_reload() -> bool {
    true
}

struct LoadedMod {
    /// 注销未完成时会被取走交给隔离区，避免 .so 在回调仍被引用时卸载。
    _library: Option<Library>,
    init: Init,
    cleanup: Cleanup,
    initialized: bool,
    /// 初始化失败且注销未完成：cleanup 已经跑过，下次只重试注销。
    cleanup_pending: bool,
    hot_reload: bool,
    /// 模组清单里声明的 api_version：诊断 init 失败时用，也是传给模组的
    /// RawContext.abi_version（协商版本，不是宿主上限）。
    declared_abi: c_int,
    _strings: [CString; 4],
    context: RawContextV25,
    info: MultiplayerInfo,
}

// All pointers refer to immutable strings owned by the same instance.
// Calls into the native module are serialized by the loader mutex.
unsafe impl Send for LoadedMod {}

type Mods = HashMap<Vec<u8>, Box<LoadedMod>>;

/// 初始化失败但内核拒绝注销时，这里保存还没被释放的原生库。
/// 注册表里仍有指向它内部函数的条目，卸载 .so 会把它们变成野指针。
struct QuarantinedLib {
    id: Vec<u8>,
    /// 只为延长原生库生命周期而持有；注销成功后才随条目一起释放。
    _library: Library,
}

fn quarantined_libs() -> &'static Mutex<Vec<QuarantinedLib>> {
    static QUARANTINE: OnceLock<Mutex<Vec<QuarantinedLib>>> = OnceLock::new();
    QUARANTINE.get_or_init(|| Mutex::new(Vec::new()))
}

/// 同一个 owner 还有隔离中的库时，两条加载入口都必须拒绝它：
/// 否则开发扫描清单里重复的一行会重新 open/init，在旧注册项上叠一层新的。
fn quarantined_contains(id: &[u8]) -> bool {
    quarantined_libs()
        .lock()
        .unwrap()
        .iter()
        .any(|entry| entry.id == id)
}

/// 初始化失败后的统一回滚：注销该 owner 注册过的全部内容。
/// 开发扫描与普通加载必须共用同一条路径，否则开发路径会把物品/弹幕/NPC/音效/
/// 事件留在注册表里，而它们挂着的是马上要被卸载的 .so 里的回调。
/// 返回没能清干净的类别；非空表示内核拒绝注销，调用方必须让库继续驻留。
unsafe fn rollback(id: &CStr, logs: *const c_char) -> Vec<&'static str> {
    let mut failed = Vec::new();
    // 先撤配方：它们只引用物品 ID，不参与回调。
    recipes::remove(id);
    // 物品条目里存着攻击与弹幕绑定，先撤物品等于先解除绑定再撤弹幕；
    // items::remove 内部已经按这个依赖顺序处理。
    if !items::remove(id) {
        failed.push("items");
    }
    if !weapon::remove(id) {
        failed.push("weapons");
    }
    if !npc::remove(id) {
        failed.push("npcs");
    }
    audio::remove(id);
    npc::world_event::remove(id);
    // 内核侧注销返回值只说明"调用没报错"，所以这里再按 owner 数一遍
    // 注册表里剩下的条目：全部为 0 才算这个 owner 真的清干净了。
    // AI 作者排查"init 失败后游戏闪退"时看这一行。
    if !logs.is_null() {
        let items_left = items::count(id);
        let projectiles_left = items::player_projectile::count(id);
        let recipes_left = recipes::count(id) + recipes::pending_count(id);
        let clean =
            failed.is_empty() && items_left == 0 && projectiles_left == 0 && recipes_left == 0;
        let message = format!(
            "rollback: {} left items={items_left} projectiles={projectiles_left} recipes={recipes_left}{}",
            id.to_string_lossy(),
            if failed.is_empty() {
                String::new()
            } else {
                format!(" refused={}", failed.join("/"))
            }
        );
        write_log(
            logs,
            if clean { 1 } else { 2 },
            message.as_ptr(),
            message.len(),
        );
    }
    failed
}

/// 重试隔离区里的注销；只有确认清干净才释放原生库。
unsafe fn retry_quarantined() {
    let owners: Vec<Vec<u8>> = quarantined_libs()
        .lock()
        .unwrap()
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    for owner in owners {
        let Ok(id) = CString::new(owner.clone()) else {
            continue;
        };
        if rollback(&id, std::ptr::null()).is_empty() {
            quarantined_libs()
                .lock()
                .unwrap()
                .retain(|entry| entry.id != owner);
        }
    }
}

fn mods() -> &'static Mutex<Mods> {
    static MODS: OnceLock<Mutex<Mods>> = OnceLock::new();
    MODS.get_or_init(|| Mutex::new(HashMap::new()))
}

const WORKSHOP_LOADED: u32 = 1;
const WORKSHOP_CLEANUP_PENDING: u32 = 2;

fn workshop_mod_snapshot() -> Result<Vec<(CString, u32)>, c_int> {
    let mods = mods().try_lock().map_err(|_| ERROR)?;
    let mut snapshot = Vec::with_capacity(mods.len());
    for entry in mods.values() {
        let state = if entry.cleanup_pending {
            WORKSHOP_CLEANUP_PENDING
        } else if entry.initialized {
            WORKSHOP_LOADED
        } else {
            0
        };
        snapshot.push((entry._strings[0].clone(), state));
    }
    snapshot.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(snapshot)
}

fn workshop_mod_config(loader_dir: &Path, id: &str) -> Option<Config> {
    if !dev_id_allowed(id) || matches!(id, "." | "..") {
        return None;
    }
    let bytes = fs::read(loader_dir.join("mod").join(id)).ok()?;
    let config: Config = serde_json::from_slice(&bytes).ok()?;
    if !(2..=ABI_VERSION).contains(&config.api_version)
        || config.version_code < 1
        || config.version.trim().is_empty()
        || config.lib_name.is_empty()
        || !config
            .lib_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    library_path(&loader_dir.join("private").join(id), &config.lib_name).ok()?;
    Some(config)
}

fn workshop_mod_can_toggle(loader_dir: &Path, id: &str) -> bool {
    if let Ok(mods) = mods().try_lock() {
        if let Some(module) = mods.get(id.as_bytes()) {
            return module.hot_reload && !module.cleanup_pending;
        }
    }
    workshop_mod_config(loader_dir, id).is_some_and(|config| config.hot_reload)
}

unsafe fn workshop_set_mod(loader_dir: &Path, name: &str, enabled: bool) -> Result<(), c_int> {
    if !dev_id_allowed(name) || matches!(name, "." | "..") {
        return Err(INVALID);
    }
    let id = CString::new(name).map_err(|_| INVALID)?;
    let mut mods = mods().try_lock().map_err(|_| ERROR)?;
    if quarantined_contains(id.to_bytes()) {
        return Err(ERROR);
    }
    if !mods.contains_key(id.to_bytes()) {
        if !enabled {
            return Ok(());
        }
        if !workshop_mod_config(loader_dir, name).is_some_and(|config| config.hot_reload) {
            return Err(INVALID);
        }
        let path = CString::new(
            loader_dir
                .join("mod")
                .join(name)
                .to_string_lossy()
                .as_bytes(),
        )
        .map_err(|_| INVALID)?;
        let dir = CString::new(
            loader_dir
                .join("private")
                .join(name)
                .to_string_lossy()
                .as_bytes(),
        )
        .map_err(|_| INVALID)?;
        let manifest = Manifest {
            path: path.as_ptr(),
            mod_id: id.as_ptr(),
            private_dir: dir.as_ptr(),
            logs_dir: ptr::null(),
        };
        let module = open_mod(&manifest, &id)?;
        if !module.hot_reload {
            return Err(INVALID);
        }
        mods.insert(id.to_bytes().to_vec(), Box::new(module));
    }
    let module = mods.get_mut(id.to_bytes()).ok_or(MISSING)?;
    if !module.hot_reload {
        return Err(INVALID);
    }
    if enabled {
        return initialize_mod(&id, module);
    }
    if module.initialized {
        (module.cleanup)(std::ptr::from_ref(&module.context).cast());
        module.initialized = false;
    }
    // Keep the image and its metadata alive for engine references and reactivation.
    module.cleanup_pending = !rollback(&id, module._strings[2].as_ptr()).is_empty();
    if module.cleanup_pending {
        Err(ERROR)
    } else {
        Ok(())
    }
}

/// Enumerates this loader's in-process mod records for a workshop host.
/// State bits are loaded (1) and cleanup pending (2). Capability bits are
/// currently zero. The host combines each ID with its provider ID.
/// The visitor runs after releasing the loader lock and returns zero to stop.
/// The ID is valid only for the duration of the visitor call.
///
/// # Safety
/// The caller must provide a valid C visitor and keep user_data valid for
/// every visitor call.
#[no_mangle]
pub unsafe extern "C" fn rustloader_workshop_visit_v1(
    visitor: Option<unsafe extern "C" fn(*mut c_void, *const c_char, u32, u32) -> c_int>,
    user_data: *mut c_void,
) -> c_int {
    let Some(visitor) = visitor else {
        return INVALID;
    };
    let snapshot = match workshop_mod_snapshot() {
        Ok(snapshot) => snapshot,
        Err(code) => return code,
    };
    for (id, state) in snapshot {
        if visitor(user_data, id.as_ptr(), state, 0) == 0 {
            break;
        }
    }
    OK
}

unsafe fn mod_id(manifest: &Manifest) -> Result<&CStr, c_int> {
    if manifest.mod_id.is_null() {
        return Err(INVALID);
    }
    let id = CStr::from_ptr(manifest.mod_id);
    if id.to_bytes().is_empty() {
        return Err(INVALID);
    }
    Ok(id)
}

unsafe fn path_text(value: *const c_char) -> Result<String, c_int> {
    if value.is_null() {
        return Err(INVALID);
    }
    let value = CStr::from_ptr(value).to_str().map_err(|_| INVALID)?;
    if value.is_empty() {
        return Err(INVALID);
    }
    Ok(value.to_owned())
}

fn io_error(error: std::io::Error) -> c_int {
    if error.kind() == std::io::ErrorKind::NotFound {
        MISSING
    } else {
        ERROR
    }
}

unsafe extern "C" fn write_log(
    logs_dir: *const c_char,
    level: c_int,
    bytes: *const u8,
    len: usize,
) -> c_int {
    if bytes.is_null() || len > 64 * 1024 {
        return INVALID;
    }
    let Ok(logs_dir) = path_text(logs_dir) else {
        return INVALID;
    };
    let message = std::slice::from_raw_parts(bytes, len);
    let label = match level {
        0 => "INFO",
        1 => "WARN",
        2 => "ERROR",
        _ => return INVALID,
    };
    let path = Path::new(&logs_dir).join("rustloader.log");
    let open = || fs::OpenOptions::new().create(true).append(true).open(&path);
    let file = match open() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(&logs_dir).and_then(|()| open())
        }
        result => result,
    };
    let message = String::from_utf8_lossy(message);
    let result =
        file.and_then(|mut file| file.write_all(format!("[{label}] {message}\n").as_bytes()));
    match result {
        Ok(()) => OK,
        Err(error) => {
            #[cfg(target_os = "android")]
            if let Ok(fallback) = CString::new(format!("{logs_dir}: {message} (file log: {error})"))
            {
                if __android_log_write(level + 4, c"RustLoader".as_ptr(), fallback.as_ptr()) > 0 {
                    return OK;
                }
            }
            io_error(error)
        }
    }
}

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn library_path(private_dir: &Path, name: &str) -> Result<PathBuf, c_int> {
    let arch = match ARCH {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        "arm" => "arm",
        _ => return Err(INVALID),
    };
    let dir = private_dir.join("lib");
    let specific = dir.join(format!("{DLL_PREFIX}{name}.{OS}.{arch}.{DLL_EXTENSION}"));
    match specific.metadata() {
        Ok(_) => specific.canonicalize().map_err(io_error),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => dir
            .join(format!("{DLL_PREFIX}{name}.{OS}.{DLL_EXTENSION}"))
            .canonicalize()
            .map_err(io_error),
        Err(e) => Err(io_error(e)),
    }
}

/// 加载器自己的包 ID；dev-scan 时用它定位"加载器目录"。
const LOADER_ID: &str = "zhuxihan123.rustloader";
/// dev-scan 只做一次；内核不保证对加载器自己调用 init_mod，
/// 所以在第一个 mod 的 load_mod 里懒触发最可靠。
static DEV_SCANNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 每个进程只写一次启动标记（写进第一个被加载 mod 的日志）。
///
/// 日志是追加的，同一份文件里会混着好几个版本的多次启动；没有标记就只能靠
/// 人工回忆"这段是哪个包跑的"。有了这一行，`tools/combat_trace.py` 和人工排查
/// 都能按最近一次启动切段。
static BOOT_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn log_boot(manifest: &Manifest) {
    if manifest.logs_dir.is_null() || BOOT_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let text = format!(
        "rustloader {} (ABI {}) starting",
        env!("CARGO_PKG_VERSION"),
        ABI_VERSION
    );
    write_log(manifest.logs_dir, 0, text.as_ptr(), text.len());
}

/// dev-scan 只接受形如 `example.demo` 的包 ID，拒绝路径分隔符与 `..`，防止越界。
fn dev_id_allowed(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-'
        })
}

/// opt-in 的开发期目录扫描（默认关闭）。
///
/// 开关文件：`<mods_root>/zhuxihan123.rustloader/dev-scan`，每行一个包 ID（`#` 开头是注释）。
/// 只加载文件里明确列出的包；包的文件位置与 TEF 导入后的布局一致：
/// `mod/<pkgId>` 描述文件 + `private/<pkgId>/lib/*.so`。
/// TEF 清单里已有的 ID 会跳过，避免重复加载。不改 TEF 的 db。
///
/// 已知限制：不读 TEF 的 db，因此无法区分"被 TEF 禁用的旧包"与"从未导入的
/// 新包"（两者都不在 `enables.txt` 里）。若把已被 TEF 禁用的包 ID 留在清单里，
/// 它仍会被重新加载——规避办法是禁用时把它也从 dev-scan 清单里删掉。
unsafe fn dev_scan(manifest: &Manifest, mods: &mut Mods) {
    let Ok(private_dir) = path_text(manifest.private_dir) else {
        return;
    };
    let private = Path::new(&private_dir);
    // 不同版本/不同 mod 传进来的 private_dir 深度不同：
    //   <mods>/<loader_id>/private         （加载器自身）
    //   <mods>/<loader_id>/private/<id>    （某个子 mod）
    // 逐候选找出真正含 dev-scan 或 mod/ 的加载器目录。
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = private.parent() {
        if let Some(grand) = parent.parent() {
            candidates.push(grand.join(LOADER_ID));
        }
        candidates.push(parent.to_path_buf());
    }
    if let Some(grand) = private.parent().and_then(Path::parent) {
        candidates.push(grand.to_path_buf());
    }
    let Some(loader_dir) = candidates
        .iter()
        .find(|dir| dir.join("dev-scan").is_file() || dir.join("mod").is_dir())
    else {
        // TODO(dev-scan): 诊断用，稳定后删除。
        if !manifest.logs_dir.is_null() {
            let text = format!("dev-scan: loader dir not found (private_dir={private_dir})");
            write_log(manifest.logs_dir, 1, text.as_ptr(), text.len());
        }
        return;
    };
    let Ok(list) = fs::read_to_string(loader_dir.join("dev-scan")) else {
        // TODO(dev-scan): 诊断用，稳定后删除。
        if !manifest.logs_dir.is_null() {
            let text = format!(
                "dev-scan: no dev-scan file under {}",
                loader_dir.to_string_lossy()
            );
            write_log(manifest.logs_dir, 1, text.as_ptr(), text.len());
        }
        return;
    };
    let mut loaded = 0usize;
    let mut attempted = 0usize;
    // 清单里同一个 ID 写两行时第二行不能重新加载：第一次失败且注销未完成时
    // 库已经进了隔离区，必须等它清完才允许再加载。
    let mut seen: Vec<&str> = Vec::new();
    for line in list.lines() {
        let id = line.trim();
        if id.is_empty() || id.starts_with('#') || !dev_id_allowed(id) || seen.contains(&id) {
            continue;
        }
        seen.push(id);
        if mods.contains_key(id.as_bytes()) || quarantined_contains(id.as_bytes()) {
            continue;
        }
        let Ok(cid) = CString::new(id) else {
            continue;
        };
        let path = loader_dir.join("mod").join(id);
        let dir = loader_dir.join("private").join(id);
        let (Ok(path_c), Ok(dir_c), Ok(logs_c)) = (
            CString::new(path.to_string_lossy().as_bytes()),
            CString::new(dir.to_string_lossy().as_bytes()),
            CString::new(dir.join("logs").to_string_lossy().as_bytes()),
        ) else {
            continue;
        };
        let dev = Manifest {
            path: path_c.as_ptr(),
            mod_id: cid.as_ptr(),
            private_dir: dir_c.as_ptr(),
            logs_dir: logs_c.as_ptr(),
        };
        let fail = |message: &str| {
            write_log(logs_c.as_ptr(), 2, message.as_ptr(), message.len());
        };
        attempted += 1;
        match open_mod(&dev, &cid) {
            Ok(mut module) => {
                // 与 init_mod 走同一条配方事务：add_item_recipe 只在 pending
                // 存在且 owner 匹配时才会入队，否则返回 ERROR。
                let pending = recipes::begin(&cid);
                let code = (module.init)(std::ptr::from_ref(&module.context).cast());
                if code == OK {
                    pending.commit();
                    module.initialized = true;
                    mods.insert(cid.to_bytes().to_vec(), Box::new(module));
                    loaded += 1;
                } else {
                    drop(pending);
                    (module.cleanup)(std::ptr::from_ref(&module.context).cast());
                    let mut message = format!(
                        "dev-scan: init failed for {id}: manifest_api={} negotiated={} host_max={} code={code}",
                        module.declared_abi, module.declared_abi, ABI_VERSION
                    );
                    if rollback(&cid, logs_c.as_ptr()).is_empty() {
                        fail(&message);
                    } else {
                        // 注销没完成：模块离开作用域时 Drop 会把库交给隔离区，
                        // 已经注册的回调不会指向被卸载的代码。
                        module.cleanup_pending = true;
                        message.push_str("; cleanup incomplete, module kept loaded");
                        fail(&message);
                    }
                }
            }
            Err(code) => fail(&format!("dev-scan: open failed for {id} (code {code})")),
        }
    }
    let summary = format!("dev-scan: {loaded}/{attempted} mod(s) loaded");
    if !manifest.logs_dir.is_null() {
        write_log(manifest.logs_dir, 0, summary.as_ptr(), summary.len());
    }
}

unsafe fn open_mod(manifest: &Manifest, id: &CStr) -> Result<LoadedMod, c_int> {
    let config_path = path_text(manifest.path)?;
    let private_dir = path_text(manifest.private_dir)?;
    let data = fs::read(config_path).map_err(io_error)?;
    let config: Config = serde_json::from_slice(&data).map_err(|_| INVALID)?;
    if !(2..=ABI_VERSION).contains(&config.api_version)
        || config.version_code < 1
        || config.version.trim().is_empty()
        || config.lib_name.is_empty()
        || !config
            .lib_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(INVALID);
    }
    let version = CString::new(config.version).map_err(|_| INVALID)?;
    let logs_dir =
        if manifest.logs_dir.is_null() || CStr::from_ptr(manifest.logs_dir).to_bytes().is_empty() {
            CString::new(
                Path::new(&private_dir)
                    .join("logs")
                    .to_string_lossy()
                    .as_bytes(),
            )
            .map_err(|_| INVALID)?
        } else {
            CStr::from_ptr(manifest.logs_dir).to_owned()
        };
    let path = library_path(Path::new(&private_dir), &config.lib_name)?;
    let strings = [
        id.to_owned(),
        CString::new(private_dir).map_err(|_| INVALID)?,
        logs_dir,
        version,
    ];
    let log_failure = |message: &str| {
        write_log(strings[2].as_ptr(), 2, message.as_ptr(), message.len());
    };
    let library = Library::new(&path).map_err(|error| {
        log_failure(&format!("could not open {}: {error}", path.display()));
        ERROR
    })?;
    let init = *library.get::<Init>(b"rust_mod_init\0").map_err(|error| {
        log_failure(&format!("missing rust_mod_init: {error}"));
        INVALID
    })?;
    let cleanup = *library
        .get::<Cleanup>(b"rust_mod_cleanup\0")
        .map_err(|error| {
            log_failure(&format!("missing rust_mod_cleanup: {error}"));
            INVALID
        })?;
    Ok(LoadedMod {
        _library: Some(library),
        init,
        cleanup,
        initialized: false,
        cleanup_pending: false,
        hot_reload: config.hot_reload,
        declared_abi: config.api_version,
        context: RawContextV25 {
            base: RawContextV24 {
            base: RawContextV23 {
            base: RawContextV22 {
            base: RawContextV21 {
            base: RawContextV20 {
            base: RawContextV19 {
            base: RawContextV18 {
                base: RawContextV17 {
                    base: RawContextV16 {
                        base: RawContextV15 {
                            base: RawContextV14 {
                                base: RawContextV13 {
                                    base: RawContextV12 {
                                        base: RawContextV11 {
                                            base: RawContextV10 {
                                                base: RawContextV9 {
                                                    base: RawContextV8 {
                                                        base: RawContextV7 {
                                                            base: RawContextV6 {
                                                                base: RawContextV5 {
                                                                    base: RawContext {
                                                                        abi_version:
                                                                            config
                                                                                .api_version,
                                                                        mod_id: strings[0].as_ptr(),
                                                                        private_dir: strings[1]
                                                                            .as_ptr(),
                                                                        logs_dir: strings[2]
                                                                            .as_ptr(),
                                                                        log: write_log,
                                                                        register_stack_weapon:
                                                                            weapon::register,
                                                                        add_recipe: recipes::queue,
                                                                        register_npc: npc::register,
                                                                        register_extended_npc:
                                                                            npc::register_extended,
                                                                    },
                                                                    set_town_dialogue:
                                                                        npc::set_town_dialogue,
                                                                },
                                                                set_town_arrival:
                                                                    npc::town_arrival::enable,
                                                            },
                                                            set_town_shop: npc::town_shop::enable,
                                                        },
                                                        set_town_preferences:
                                                            npc::town_mood::enable,
                                                    },
                                                    set_npc_attack: npc::npc_attack::enable,
                                                },
                                                set_boss_dash: npc::npc_attack::enable_dash,
                                            },
                                            set_npc_action: npc::npc_action::enable,
                                        },
                                        set_npc_chain: npc::npc_chain::enable,
                                        set_boss_laser: npc::npc_laser::enable,
                                    },
                                    set_beam_pattern: npc::npc_laser::enable_pattern,
                                    set_boss_parts: npc::npc_chain::enable_parts,
                                },
                                set_boss_health_bar: npc::npc_chain::enable_bar,
                            },
                            configure_sound: audio::configure,
                            play_sound: audio::play,
                        },
                        register_tool: weapon::register_tool,
                    },
                    register_event: npc::world_event::register,
                },
                set_event_rules: npc::world_event::set_rules,
            },
            set_event_end: npc::world_event::set_end,
            },
            set_event_visuals: npc::world_event::set_visuals,
            },
            set_event_icon: npc::world_event::set_icon,
            },
            register_item: items::register,
            add_item_recipe: recipes::queue_item,
            },
            set_item_attack: items::combat::set_attack,
            set_item_equipment: items::combat::set_equipment,
            set_accessory_texture: items::armor_visual::set_accessory,
            set_armor_texture: items::armor_visual::set_texture,
            set_armor_set: items::combat::set_armor_set,
            },
            register_projectile: items::player_projectile::register,
            bind_projectile: items::player_projectile::bind,
            set_equip_effect: items::combat::set_effect,
            set_armor_set_effect: items::combat::set_set_effect,
            set_ammo_group: items::ammo_group::configure,
            },
            set_projectile_burst: items::player_projectile::set_burst,
        },
        info: MultiplayerInfo {
            mod_id: strings[0].as_ptr(),
            is_multiplayer_safe: config.multiplayer_safe as c_int,
            version_code: config.version_code,
            version: strings[3].as_ptr(),
        },
        _strings: strings,
    })
}

unsafe fn operate(
    manifest: *mut Manifest,
    operation: impl FnOnce(&Manifest, &CStr, &mut Mods) -> Result<(), c_int>,
) -> c_int {
    let Some(manifest) = manifest.as_ref() else {
        return INVALID;
    };
    let Ok(id) = mod_id(manifest) else {
        return INVALID;
    };
    let Ok(mut mods) = mods().try_lock() else {
        return ERROR;
    };
    operation(manifest, id, &mut mods).err().unwrap_or(OK)
}

unsafe extern "C" fn load_mod(manifest: *mut Manifest) -> c_int {
    operate(manifest, |manifest, id, mods| {
        log_boot(manifest);
        npc::menu::install_once(manifest.logs_dir);
        retry_quarantined();
        let owner = id.to_bytes();
        if quarantined_contains(owner) {
            // 上次清理没完成：这时候再 init 会在旧注册项上叠加新注册项。
            if !manifest.logs_dir.is_null() {
                let message = format!(
                    "load_mod refused for {}: previous cleanup incomplete",
                    id.to_string_lossy()
                );
                write_log(manifest.logs_dir, 2, message.as_ptr(), message.len());
            }
            return Err(ERROR);
        }
        // 之前 init 失败、注销没做完的模块：只重试注销，不重复 init/cleanup。
        for module in mods.values_mut() {
            if module.cleanup_pending
                && rollback(&module._strings[0], module._strings[2].as_ptr()).is_empty()
            {
                module.cleanup_pending = false;
            }
        }
        if !mods.contains_key(owner) {
            let module = open_mod(manifest, id).inspect_err(|&code| {
                if let Ok(directory) = path_text(manifest.private_dir) {
                    if let Ok(logs) = CString::new(
                        Path::new(&directory)
                            .join("logs")
                            .to_string_lossy()
                            .as_bytes(),
                    ) {
                        let message =
                            format!("load_mod failed for {} (code {code})", id.to_string_lossy());
                        write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
                    }
                }
            })?;
            mods.insert(id.to_bytes().to_vec(), Box::new(module));
            if !DEV_SCANNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                dev_scan(manifest, mods);
            }
        }
        Ok(())
    })
}

unsafe extern "C" fn init_mod(manifest: *mut Manifest) -> c_int {
    operate(manifest, |_manifest, id, mods| {
        let module = mods.get_mut(id.to_bytes()).ok_or(MISSING)?;
        initialize_mod(id, module)
    })
}

unsafe fn initialize_mod(id: &CStr, module: &mut LoadedMod) -> Result<(), c_int> {
    if module.cleanup_pending {
        // 上一次初始化失败且注销没做完。内核可能不经 load_mod 再次调用
        // init_mod：这里只重试注销，绝不重复 init，也不再调用 cleanup
        // （cleanup 在失败分支里已经跑过一次，重复调用会 double-free）。
        if rollback(id, module._strings[2].as_ptr()).is_empty() {
            module.cleanup_pending = false;
        }
        return Err(ERROR);
    }
    if !module.initialized {
        let pending = recipes::begin(id);
        let code = (module.init)(std::ptr::from_ref(&module.context).cast());
        if code != OK {
            (module.cleanup)(std::ptr::from_ref(&module.context).cast());
            // 与 dev_scan 对齐：先撤销未提交配方事务，再统计回滚残余，
            // 这样计数行反映的是撤销完成后的状态。
            drop(pending);
            let failed = rollback(id, module._strings[2].as_ptr());
            // 旧版 SDK 的 export_mod 宏在 abi_version 超范围时会直接返回 -1，
            // 走不到 init 也就没有 mod 自己的日志；这里把判断依据补上。
            let message = format!(
                "init failed for {}: manifest_api={} negotiated={} host_max={} code={code}",
                id.to_string_lossy(),
                module.declared_abi,
                module.declared_abi,
                ABI_VERSION,
            );
            write_log(
                module._strings[2].as_ptr(),
                2,
                message.as_ptr(),
                message.len(),
            );
            if !failed.is_empty() {
                // 模块仍留在 mods 里，库不会卸载；把"清理未完成"记下来，
                // 下次加载/卸载时只重试注销，不再跑 init 或 cleanup。
                module.cleanup_pending = true;
                let message = format!(
                    "init failed for {}; cleanup incomplete ({}), module kept loaded",
                    id.to_string_lossy(),
                    failed.join("/")
                );
                write_log(
                    module._strings[2].as_ptr(),
                    2,
                    message.as_ptr(),
                    message.len(),
                );
            }
            return Err(ERROR);
        }
        pending.commit();
        module.initialized = true;
    }
    Ok(())
}

impl Drop for LoadedMod {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { (self.cleanup)(std::ptr::from_ref(&self.context).cast()) };
            recipes::remove(&self._strings[0]);
            audio::remove(&self._strings[0]);
            npc::world_event::remove(&self._strings[0]);
        }
        if self.cleanup_pending {
            // 内核拒绝注销：注册表里还有指向这个库的条目，卸载 .so 会让它们
            // 变成野指针。把库交给隔离区，下次加载时重试注销。
            if let Some(library) = self._library.take() {
                quarantined_libs().lock().unwrap().push(QuarantinedLib {
                    id: self._strings[0].as_bytes().to_vec(),
                    _library: library,
                });
            }
        }
    }
}

unsafe extern "C" fn unload_mod(manifest: *mut Manifest) -> c_int {
    operate(manifest, |_, id, mods| {
        // init 失败时 cleanup 已经跑过一次，这里只重试注销。
        if !rollback(id, std::ptr::null()).is_empty() {
            return Err(ERROR);
        }
        mods.remove(id.to_bytes()).ok_or(MISSING)?;
        Ok(())
    })
}

unsafe extern "C" fn multiplayer_info(manifest: *mut Manifest) -> *const MultiplayerInfo {
    let Some(manifest) = manifest.as_ref() else {
        return ptr::null();
    };
    let Ok(id) = mod_id(manifest) else {
        return ptr::null();
    };
    let Ok(mods) = mods().try_lock() else {
        return ptr::null();
    };
    mods.get(id.to_bytes())
        .map_or(ptr::null(), |module| &module.info)
}

#[repr(C)]
struct LoaderEntry {
    info: *mut c_void,
    ops: *mut c_void,
    package: *mut c_void,
    private_dir: *const c_char,
    logs_dir: *const c_char,
}

extern "C" fn init_loader(entry: *mut c_void) -> c_int {
    static WORKSHOP_LOGS: OnceLock<CString> = OnceLock::new();
    unsafe {
        if let Some(entry) = entry.cast::<LoaderEntry>().as_ref() {
            let files = [entry.private_dir, entry.logs_dir]
                .into_iter()
                .find_map(|value| {
                    let path = path_text(value).ok()?;
                    Path::new(&path)
                        .ancestors()
                        .find(|part| {
                            part.file_name()
                                .is_some_and(|name| name == "modloader" || name == "mods")
                        })?
                        .parent()
                        .map(Path::to_path_buf)
                });
            if let Some(files) = files {
                let logs = files
                    .join("mods")
                    .join(LOADER_ID)
                    .join("logs")
                    .join("workshop");
                let _ = fs::create_dir_all(&logs);
                if let Ok(path) = CString::new(logs.to_string_lossy().as_bytes()) {
                    let logs = WORKSHOP_LOGS.get_or_init(|| path);
                    npc::menu::install_once(logs.as_ptr());
                }
            }
        }
    }
    OK
}

extern "C" fn cleanup_loader(_: *mut c_void) -> c_int {
    let Ok(mut mods) = mods().try_lock() else {
        return ERROR;
    };
    // 隔离区里还压着上次注销失败的库：先重试，清不掉就不能宣称清理成功，
    // 否则残留条目引用的既有模组函数，也可能有加载器自己的 trampoline。
    unsafe { retry_quarantined() };
    if !quarantined_libs().lock().unwrap().is_empty() {
        return ERROR;
    }
    if mods.keys().any(|id| {
        let Ok(id) = CString::new(id.as_slice()) else {
            return true;
        };
        !unsafe { rollback(&id, std::ptr::null()) }.is_empty()
    }) {
        return ERROR;
    }
    if !items::ammo_group::shutdown()
        || !items::player_projectile::shutdown()
        || !items::armor_visual::shutdown()
        || !items::combat::shutdown()
        || !audio::shutdown()
        || !npc::shutdown()
        || weapon::shutdown() != OK
    {
        return ERROR;
    }
    mods.clear();
    recipes::shutdown()
}

extern "C" fn loader_info() -> *const LoaderInfo {
    static INFO: LoaderInfo = LoaderInfo {
        pkg_id: c"zhuxihan123.rustloader".as_ptr(),
        version_code: 222,
        version: c"0.1.222".as_ptr(),
        api_version: 1,
        plugin_dependencies_sizes: 0,
        plugin_dependencies: ptr::null(),
    };
    &INFO
}

#[no_mangle]
pub extern "C" fn ml_create() -> *const LoaderOps {
    static OPS: LoaderOps = LoaderOps {
        load_mod,
        unload_mod,
        reload_mod: None,
        init_mod,
        get_multiplayer_info: multiplayer_info,
        init_ml: init_loader,
        cleanup_ml: cleanup_loader,
        get_info: loader_info,
    };
    &OPS
}
