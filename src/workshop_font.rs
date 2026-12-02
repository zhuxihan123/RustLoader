use super::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Role {
    Item,
    Mouse,
    Death,
    Combat,
    Crit,
}

impl Role {
    fn from_path(path: &str) -> Option<Self> {
        match path.to_ascii_lowercase().as_str() {
            "item_stack/item_stack.fnt" => Some(Self::Item),
            "mouse_text/mouse_text.fnt" => Some(Self::Mouse),
            "death_text/death_text.fnt" => Some(Self::Death),
            "combat_text/combat_text.fnt" => Some(Self::Combat),
            "combat_crit/combat_crit.fnt" => Some(Self::Crit),
            _ => None,
        }
    }
}

// PE 1.4.6 SpriteFont.Glyph is a 56-byte blittable value.
#[repr(C)]
struct Glyph {
    character: u16,
    padding: u16,
    bounds: [i32; 4],
    cropping: [i32; 4],
    bearings: [f32; 4],
    page: u8,
    tail: [u8; 3],
}
const _: () = assert!(std::mem::size_of::<Glyph>() == 56);

struct Face {
    role: Role,
    height: i32,
    glyphs: Vec<Glyph>,
    pages: Vec<String>,
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut parts = tag.split('"');
    while let (Some(prefix), Some(value)) = (parts.next(), parts.next()) {
        let key = prefix
            .trim_end()
            .strip_suffix('=')
            .and_then(|key| key.split_whitespace().last());
        if key == Some(name) {
            return Some(value);
        }
    }
    None
}

fn parse_font(role: Role, xml: &str) -> Result<Face, &'static str> {
    let invalid = "BMFont 字形表格式有误";
    let mut height = 0;
    let mut pages = BTreeMap::new();
    let mut glyphs = BTreeMap::new();
    for tag in xml
        .split('<')
        .filter_map(|text| text.split_once('>').map(|(tag, _)| tag))
    {
        let number = |key| {
            attribute(tag, key)
                .and_then(|value| value.parse::<i32>().ok())
                .ok_or(invalid)
        };
        if tag.starts_with("common ") {
            height = number("lineHeight")?;
        } else if tag.starts_with("page ") {
            let id = u8::try_from(number("id")?).map_err(|_| invalid)?;
            let file = attribute(tag, "file").ok_or(invalid)?;
            let mut parts = Path::new(file).components();
            if !matches!(parts.next(), Some(std::path::Component::Normal(_)))
                || parts.next().is_some()
                || file.contains('\\')
            {
                return Err(invalid);
            }
            if pages.insert(id, file.to_owned()).is_some() {
                return Err(invalid);
            }
        } else if tag.starts_with("char ") {
            let Ok(character) = u16::try_from(number("id")?) else {
                continue;
            };
            // PE reserves 0xFFFF as a missing-glyph sentinel.
            if character == u16::MAX {
                continue;
            }
            let width = number("width")?;
            let advance = number("xadvance")?;
            let glyph = Glyph {
                character,
                padding: 0,
                bounds: [number("x")?, number("y")?, width, number("height")?],
                cropping: [
                    number("xoffset")?,
                    number("yoffset")?,
                    width,
                    number("height")?,
                ],
                bearings: [
                    0.0,
                    advance.saturating_sub(width) as f32,
                    width as f32,
                    advance as f32,
                ],
                page: u8::try_from(number("page")?).map_err(|_| invalid)?,
                tail: [0; 3],
            };
            if glyph.bounds.iter().any(|value| *value < 0)
                || glyphs.insert(character, glyph).is_some()
            {
                return Err(invalid);
            }
        }
    }
    if height <= 0
        || pages.is_empty()
        || glyphs.is_empty()
        || pages
            .keys()
            .copied()
            .enumerate()
            .any(|(index, page)| index != page as usize)
        || glyphs
            .values()
            .any(|glyph| !pages.contains_key(&glyph.page))
    {
        return Err(invalid);
    }
    Ok(Face {
        role,
        height,
        glyphs: glyphs.into_values().collect(),
        pages: pages.into_values().collect(),
    })
}

enum Message {
    Count(usize),
    Face(Face),
    Page(i32, i32, Vec<u8>),
    Complete,
}

fn stream_font(
    name: &str,
    sender: &SyncSender<Result<Message, &'static str>>,
) -> Result<(), &'static str> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some() {
        return Err("字体包文件名无效");
    }
    let dir = workshop_extension_dir("font").ok_or("字体包目录不可用")?;
    let file =
        std::fs::File::open(dir.join("font_packs").join(name)).map_err(|_| "无法打开字体包")?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "无法读取字体包 ZIP")?;
    let mut by_path = BTreeMap::new();
    let mut faces = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|_| "无法读取字体包条目")?;
        if !entry.is_file() || entry.enclosed_name().is_none() {
            continue;
        }
        let path = entry.name().replace('\\', "/").to_ascii_lowercase();
        if let Some(role) = Role::from_path(&path) {
            faces.push((index, role, path.clone()));
        }
        if by_path.insert(path, index).is_some() {
            return Err("字体包内有重复文件名");
        }
    }
    let mut specs = Vec::new();
    for (index, role, path) in faces {
        let mut xml = String::new();
        zip.by_index(index)
            .map_err(|_| "无法打开字体字形表")?
            .take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut xml)
            .map_err(|_| "无法读取字体字形表")?;
        if xml.len() > 8 * 1024 * 1024 {
            return Err("字体字形表过大");
        }
        specs.push((parse_font(role, &xml)?, path));
    }
    if specs.is_empty() {
        return Err("没有找到支持的 PE BMFont 字形表");
    }
    let count = specs.iter().map(|(face, _)| face.pages.len()).sum();
    if sender.send(Ok(Message::Count(count))).is_err() {
        return Ok(());
    }
    for (face, path) in specs {
        let dir = path.rsplit_once('/').ok_or("字体页路径无效")?.0;
        let pages = face.pages.clone();
        // Validate each page's glyph rectangles before publishing the new font.
        let mut bounds = vec![(0, 0); pages.len()];
        for glyph in &face.glyphs {
            let page = &mut bounds[glyph.page as usize];
            page.0 = page.0.max(glyph.bounds[0].saturating_add(glyph.bounds[2]));
            page.1 = page.1.max(glyph.bounds[1].saturating_add(glyph.bounds[3]));
        }
        if sender.send(Ok(Message::Face(face))).is_err() {
            return Ok(());
        }
        for (page, (right, bottom)) in pages.into_iter().zip(bounds) {
            let index = *by_path
                .get(&format!("{dir}/{}", page.to_ascii_lowercase()))
                .ok_or("字体包缺少字形贴图页")?;
            let entry = zip.by_index(index).map_err(|_| "无法读取字形贴图页")?;
            let (width, height, rgba) =
                decode_workshop_png(entry).ok_or("字形贴图页解码失败或尺寸超限")?;
            if right > width || bottom > height {
                return Err("字形位置超出贴图页");
            }
            if sender.send(Ok(Message::Page(width, height, rgba))).is_err() {
                return Ok(());
            }
        }
    }
    let _ = sender.send(Ok(Message::Complete));
    Ok(())
}

struct Rooted {
    value: Handle,
    root: Handle,
}

impl Rooted {
    unsafe fn new(value: Handle) -> Option<Self> {
        if value.is_null() {
            return None;
        }
        let root = super::patchlib_object_root?(value);
        (!root.is_null()).then_some(Self { value, root })
    }
}

impl Drop for Rooted {
    fn drop(&mut self) {
        unsafe {
            if let Some(unroot) = super::patchlib_object_unroot {
                unroot(self.root);
            }
        }
    }
}

static STARTUP_SELECTION: OnceLock<Option<Option<String>>> = OnceLock::new();

pub(super) fn capture_startup_selection() {
    STARTUP_SELECTION.get_or_init(|| {
        let dir = workshop_extension_dir("font")?;
        let bytes = std::fs::read(dir.join("selected.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    });
}

#[derive(Default)]
pub(super) struct State {
    original: BTreeMap<Role, Rooted>,
}

unsafe fn build_face(face: Face, pages: &[Rooted]) -> Option<Rooted> {
    let ty = weapon::patchlib_type_get_type?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let inner = crate::npc::patchlib_type_get_inner_type?;
    let array = crate::npc::patchlib_array_create?;
    let set = super::patchlib_array_set?;
    let construct = weapon::patchlib_constructor_invoke?;
    let font = ty(
        c"Microsoft.Xna.Framework.Graphics".as_ptr(),
        c"SpriteFont".as_ptr(),
    );
    let texture = weapon::terraria_texture2d_get_class?();
    if font.is_null() || texture.is_null() {
        return None;
    }
    let glyph = inner(font, c"Glyph".as_ptr());
    let ctor = method(font, c".ctor".as_ptr(), 5);
    if glyph.is_null() || ctor.is_null() {
        return None;
    }
    let mut textures = Rooted::new(array(pages.len(), texture))?;
    let mut glyphs = Rooted::new(array(face.glyphs.len(), glyph))?;
    for (index, page) in pages.iter().enumerate() {
        let mut value = page.value;
        if !set(textures.value, index, ptr::from_mut(&mut value).cast()) {
            return None;
        }
    }
    for (index, value) in face.glyphs.iter().enumerate() {
        if !set(glyphs.value, index, ptr::from_ref(value).cast_mut().cast()) {
            return None;
        }
    }
    let fallback = [b'?' as u16, b' ' as u16]
        .into_iter()
        .find(|candidate| {
            face.glyphs
                .iter()
                .any(|glyph| glyph.character == *candidate)
        })
        .unwrap_or(face.glyphs.first()?.character);
    let mut default_character = 1_u32 | (u32::from(fallback) << 16);
    let mut height = face.height;
    let mut spacing = 0_f32;
    let mut args = [
        ptr::from_mut(&mut textures.value).cast(),
        ptr::from_mut(&mut glyphs.value).cast(),
        ptr::from_mut(&mut height).cast(),
        ptr::from_mut(&mut spacing).cast(),
        ptr::from_mut(&mut default_character).cast(),
    ];
    let mut result = ptr::null_mut();
    if !construct(ctor, &mut result, args.as_mut_ptr()) {
        return None;
    }
    Rooted::new(result)
}

unsafe fn font_slot(role: Role) -> Option<(Handle, Handle)> {
    let ty = weapon::patchlib_type_get_type?;
    let fields = weapon::patchlib_type_get_field?;
    let assets = ty(c"Terraria.GameContent".as_ptr(), c"FontAssets".as_ptr());
    let font = ty(
        c"Microsoft.Xna.Framework.Graphics".as_ptr(),
        c"SpriteFont".as_ptr(),
    );
    if assets.is_null() || font.is_null() {
        return None;
    }
    let generic = crate::npc::terraria_asset_get_generic_class?(font);
    if generic.is_null() {
        return None;
    }
    let value = fields(generic, c"Value".as_ptr());
    if value.is_null() {
        return None;
    }
    let name = match role {
        Role::Item => c"ItemStack",
        Role::Mouse => c"MouseText",
        Role::Death => c"DeathText",
        Role::Combat | Role::Crit => c"CombatText",
    };
    let mut asset = read_value::<Handle>(fields(assets, name.as_ptr()), ptr::null_mut())?;
    if matches!(role, Role::Combat | Role::Crit) {
        if asset.is_null() {
            return None;
        }
        let expected = if role == Role::Crit {
            "combat_crit"
        } else {
            "combat_text"
        };
        let name = find_field(generic, "Name");
        let string = super::town_mood::patchlib_string_cstr?;
        let array = asset;
        let count = super::patchlib_array_length?(array);
        asset = (0..count).find_map(|index| {
            let mut entry: Handle = ptr::null_mut();
            if !super::patchlib_array_at?(array, index, ptr::from_mut(&mut entry).cast())
                || entry.is_null()
            {
                return None;
            }
            let registered = read_value::<Handle>(name, entry).filter(|text| !text.is_null())?;
            let raw = string(registered);
            if raw.is_null() {
                return None;
            }
            let path = CStr::from_ptr(raw).to_str().ok()?;
            path.rsplit(['/', '\\'])
                .next()?
                .eq_ignore_ascii_case(expected)
                .then_some(entry)
        })?;
    }
    (!asset.is_null()).then_some((asset, value))
}

unsafe fn load_vanilla_font(asset: Handle, current: Handle) -> Option<Rooted> {
    let ty = weapon::patchlib_type_get_type?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let convert = super::town_mood::patchlib_string_cstr?;
    let string = patchlib_string_create?;
    let font_type = ty(
        c"Microsoft.Xna.Framework.Graphics".as_ptr(),
        c"SpriteFont".as_ptr(),
    );
    let manager = ty(
        c"Microsoft.Xna.Framework.Content".as_ptr(),
        c"ContentManager".as_ptr(),
    );
    let resources = ty(c"UnityEngine".as_ptr(), c"Resources".as_ptr());
    if [font_type, manager, resources].contains(&ptr::null_mut()) {
        return None;
    }
    let wrapper = crate::npc::terraria_asset_get_generic_class?(font_type);
    if wrapper.is_null() {
        return None;
    }
    let name = read_value::<Handle>(find_field(wrapper, "Name"), asset)?;
    if name.is_null() {
        return None;
    }
    let raw = convert(name);
    if raw.is_null() {
        return None;
    }
    let resource = CStr::from_ptr(raw).to_string_lossy().replace('\\', "/");
    extern "C" {
        fn free(value: Handle);
    }
    free(raw.cast());
    let resource = resource.strip_prefix("Content/").unwrap_or(&resource);
    if !resource.to_ascii_lowercase().starts_with("fonts/") {
        return None;
    }
    // The TEF font extension matches Content/Fonts names case-sensitively.
    // Unity resolves the same bundled resource with its lowercase path.
    let path = CString::new(format!("content/{}", resource.to_ascii_lowercase())).ok()?;
    let mut key = string(path.as_ptr());
    if key.is_null() {
        return None;
    }
    let load_resource = method(resources, c"Load".as_ptr(), 1);
    let load_font = method(manager, c"LoadSpriteFont".as_ptr(), 1);
    let instance = read_value::<Handle>(find_field(manager, "Instance"), ptr::null_mut())?;
    if load_resource.is_null() || load_font.is_null() || instance.is_null() {
        return None;
    }
    let mut args = [ptr::from_mut(&mut key).cast()];
    let mut data: Handle = ptr::null_mut();
    if !invoke(
        load_resource,
        ptr::null_mut(),
        ptr::from_mut(&mut data).cast(),
        args.as_mut_ptr(),
    ) || data.is_null()
    {
        trace_line(&format!(
            "workshop: bundled font resource unavailable: {path:?}"
        ));
        return None;
    }
    let mut loaded: Handle = ptr::null_mut();
    if !invoke(
        load_font,
        instance,
        ptr::from_mut(&mut loaded).cast(),
        args.as_mut_ptr(),
    ) || loaded == current
    {
        return None;
    }
    Rooted::new(loaded)
}

pub(super) struct Job {
    selection: Option<String>,
    receiver: Option<Receiver<Result<Message, &'static str>>>,
    face: Option<Face>,
    pages: Vec<Rooted>,
    fonts: BTreeMap<Role, Rooted>,
    pub(super) done: usize,
    pub(super) total: usize,
}

impl Job {
    pub(super) fn start(selection: Option<String>) -> Result<Self, &'static str> {
        let receiver = if let Some(name) = selection.clone() {
            let (sender, receiver) = mpsc::sync_channel(2);
            std::thread::Builder::new()
                .name("workshop-font".into())
                .spawn(move || {
                    if let Err(error) = stream_font(&name, &sender) {
                        let _ = sender.send(Err(error));
                    }
                })
                .map_err(|_| "无法启动字体读取任务")?;
            Some(receiver)
        } else {
            None
        };
        Ok(Self {
            selection,
            receiver,
            face: None,
            pages: Vec::new(),
            fonts: BTreeMap::new(),
            done: 0,
            total: 0,
        })
    }

    pub(super) unsafe fn advance(&mut self, state: &mut State) -> Result<bool, &'static str> {
        if let Some(receiver) = &self.receiver {
            let message = match receiver.try_recv() {
                Ok(message) => message?,
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => return Err("字体读取任务已中断"),
            };
            match message {
                Message::Count(count) => self.total = count,
                Message::Face(face) => self.face = Some(face),
                Message::Page(width, height, mut rgba) => {
                    let create = weapon::terraria_texture2d_create.ok_or("游戏贴图接口不可用")?;
                    self.pages.push(
                        Rooted::new(create(width, height, 4, rgba.as_mut_ptr(), rgba.len()))
                            .ok_or("字体页上传失败")?,
                    );
                    self.done += 1;
                    if self
                        .face
                        .as_ref()
                        .is_some_and(|face| face.pages.len() == self.pages.len())
                    {
                        let face = self.face.take().ok_or("字体字形表缺失")?;
                        let role = face.role;
                        let font = build_face(face, &self.pages).ok_or("PE 字体对象构造失败")?;
                        self.fonts.insert(role, font);
                        self.pages.clear();
                    }
                }
                Message::Complete => {
                    if self.face.is_some() || self.done != self.total {
                        return Err("字体贴图页不完整");
                    }
                    self.receiver = None;
                }
            }
            return Ok(false);
        }
        self.commit(state)?;
        Ok(true)
    }

    unsafe fn commit(&self, state: &mut State) -> Result<(), &'static str> {
        let dir = workshop_extension_dir("font").ok_or("字体配置目录不可用")?;
        let config = dir.join("selected.json");
        let current = std::fs::read(&config).map_err(|_| "无法读取字体配置")?;
        let custom_at_start = STARTUP_SELECTION
            .get()
            .and_then(Option::as_ref)
            .ok_or("无法确认游戏启动时使用的字体")?
            .is_some();
        let set = super::patchlib_field_set_value.ok_or("游戏字体接口不可用")?;
        let mut writes = Vec::new();
        for role in [
            Role::Item,
            Role::Mouse,
            Role::Death,
            Role::Combat,
            Role::Crit,
        ] {
            let replacement = self.fonts.get(&role);
            if replacement.is_none() && !state.original.contains_key(&role) && !custom_at_start {
                continue;
            }
            let (asset, field) = font_slot(role).ok_or("游戏字体槽尚未就绪")?;
            let before = read_value::<Handle>(field, asset)
                .and_then(|value| Rooted::new(value))
                .ok_or("无法保留当前字体")?;
            if let std::collections::btree_map::Entry::Vacant(slot) = state.original.entry(role) {
                let original = if custom_at_start {
                    load_vanilla_font(asset, before.value)
                } else {
                    Rooted::new(before.value)
                };
                slot.insert(original.ok_or("原版字体加载失败，已保留当前字体")?);
            }
            let after = replacement.unwrap_or(&state.original[&role]).value;
            writes.push((asset, field, before, after));
        }
        let encoded = serde_json::to_vec(&self.selection).map_err(|_| "无法生成字体配置")?;
        let tmp = dir.join(format!(".rustloader-font-{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| "无法写入字体配置")?;
        if file
            .write_all(&encoded)
            .and_then(|_| file.sync_all())
            .is_err()
        {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err("无法写入字体配置");
        }
        drop(file);
        let apply = || -> bool {
            for &(asset, field, _, mut value) in &writes {
                set(field, asset, ptr::from_mut(&mut value).cast());
                if read_value::<Handle>(field, asset) != Some(value) {
                    return false;
                }
            }
            std::fs::read(&config).is_ok_and(|bytes| bytes == current)
                && std::fs::rename(&tmp, &config).is_ok()
        };
        if !apply() {
            for (asset, field, before, _) in writes {
                let mut value = before.value;
                set(field, asset, ptr::from_mut(&mut value).cast());
            }
            let _ = std::fs::remove_file(&tmp);
            return Err("字体应用失败，已恢复原字体");
        }
        emit("workshop_font_reload_complete", self.fonts.len());
        Ok(())
    }
}
