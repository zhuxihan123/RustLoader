use crate::{c_char, c_int, c_void, weapon, CStr, ERROR, INVALID, OK};
use std::{
    collections::HashMap,
    ptr,
    sync::{Mutex, OnceLock},
};

type Handle = *mut c_void;

#[repr(C)]
struct Audio {
    name: *const c_char,
    rate: c_int,
    channels: c_int,
    format: c_int,
    pcm: *const i16,
    frames: u64,
    looping: bool,
    volume: f32,
}

struct Clip {
    audio: Audio,
    _pcm: Box<[i16]>,
}

// PCM is immutable, and its allocation stays valid for the lifetime of the mixer.
unsafe impl Send for Clip {}

#[no_mangle]
static mut terraria_audio_manager_play_at: Option<
    unsafe extern "C" fn(*mut Audio, f32, f32, f32, f32) -> c_int,
> = None;

type Sounds = HashMap<Vec<u8>, HashMap<c_int, Box<Clip>>>;
fn sounds() -> &'static Mutex<Sounds> {
    static SOUNDS: OnceLock<Mutex<Sounds>> = OnceLock::new();
    SOUNDS.get_or_init(Default::default)
}

pub(super) unsafe extern "C" fn configure(
    owner: *const c_char,
    cue: c_int,
    pcm: *const i16,
    count: usize,
    channels: c_int,
) -> c_int {
    if owner.is_null()
        || pcm.is_null()
        || !(0..=8).contains(&cue)
        || !(1..=2).contains(&channels)
        || count == 0
        || count
            > if cue == 8 {
                120 * 48_000 * channels as usize
            } else {
                480_000
            }
        || count % channels as usize != 0
    {
        return INVALID;
    }
    if matches!(terraria_audio_manager_play_at, None)
        || matches!(weapon::patchlib_method_invoke_args, None)
        || volume_getter().is_none()
        || (cue == 0 && install_hit().is_none())
    {
        return ERROR;
    }
    if cue == 8
        && (matches!(terraria_audio_manager_stop, None)
            || matches!(terraria_audio_manager_set_volume, None)
            || matches!(terraria_audio_manager_is_playing, None))
    {
        return ERROR;
    }
    let mut sounds = sounds().lock().unwrap();
    let bank = sounds
        .entry(CStr::from_ptr(owner).to_bytes().to_vec())
        .or_default();
    if bank.contains_key(&cue) {
        return INVALID;
    }
    let samples = std::slice::from_raw_parts(pcm, count);
    if let Some(clips) = retired()
        .lock()
        .unwrap()
        .get_mut(&(CStr::from_ptr(owner).to_bytes().to_vec(), cue))
    {
        if let Some(index) = clips
            .iter()
            .position(|clip| clip.audio.channels == channels && clip._pcm.as_ref() == samples)
        {
            bank.insert(cue, clips.swap_remove(index));
            return OK;
        }
    }
    let pcm = std::slice::from_raw_parts(pcm, count)
        .to_vec()
        .into_boxed_slice();
    bank.insert(
        cue,
        Box::new(Clip {
            audio: Audio {
                name: ptr::null(),
                rate: 48_000,
                channels,
                format: 2,
                pcm: pcm.as_ptr(),
                frames: (count / channels as usize) as u64,
                looping: cue == 8,
                volume: 1.0,
            },
            _pcm: pcm,
        }),
    );
    OK
}

unsafe fn volume_getter() -> Option<Handle> {
    let class = weapon::patchlib_type_get_type?(c"Terraria".as_ptr(), c"Main".as_ptr());
    if class.is_null() {
        return None;
    }
    let method =
        weapon::patchlib_type_get_method_by_param_count?(class, c"get_soundVolume".as_ptr(), 0);
    (!method.is_null()).then_some(method)
}

pub(super) unsafe extern "C" fn play(owner: *const c_char, cue: c_int, x: f32, y: f32) -> c_int {
    if owner.is_null() || cue == 8 || !x.is_finite() || !y.is_finite() {
        return INVALID;
    }
    if !has_sound(CStr::from_ptr(owner), cue) {
        return INVALID;
    }
    let Some(getter) = volume_getter() else {
        return ERROR;
    };
    let mut volume = 0.0_f32;
    if !weapon::patchlib_method_invoke_args.unwrap()(
        getter,
        ptr::null_mut(),
        (&mut volume as *mut f32).cast(),
        ptr::null_mut(),
    ) {
        return ERROR;
    }
    let mut sounds = sounds().lock().unwrap();
    let Some(clip) = sounds
        .get_mut(CStr::from_ptr(owner).to_bytes())
        .and_then(|bank| bank.get_mut(&cue))
    else {
        return INVALID;
    };
    if volume > 0.0 {
        // The mixer discards out-of-range sounds and may drop sounds when all voices are busy.
        terraria_audio_manager_play_at.unwrap()(&mut clip.audio, volume.clamp(0.0, 1.0), 1.0, x, y);
    }
    OK
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Position {
    x: f32,
    y: f32,
}

struct HitHook {
    id: i16,
    kind: usize,
    life: usize,
    position: usize,
}
static HIT: Mutex<Option<HitHook>> = Mutex::new(None);

unsafe fn install_hit() -> Option<()> {
    let mut hook = HIT.lock().unwrap();
    if hook.is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let install = weapon::patchlib_install_prepost_hook?;
    let npc = ty(c"Terraria".as_ptr(), c"NPC".as_ptr());
    let entity = ty(c"Terraria".as_ptr(), c"Entity".as_ptr());
    if npc.is_null() || entity.is_null() {
        return None;
    }
    let kind = field(npc, c"type".as_ptr());
    let life = field(npc, c"life".as_ptr());
    let position = field(entity, c"position".as_ptr());
    let hit = method(npc, c"HitEffect".as_ptr(), 2);
    if [kind, life, position, hit].iter().any(|p| p.is_null()) {
        return None;
    }
    let id = install(hit, Some(on_hit), None);
    if id < 0 {
        return None;
    }
    *hook = Some(HitHook {
        id,
        kind: kind as usize,
        life: life as usize,
        position: position as usize,
    });
    Some(())
}

extern "C" fn on_hit(npc: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe { hit_sound(npc) };
    false
}

unsafe fn hit_sound(npc: Handle) -> Option<()> {
    if npc.is_null() || sounds().lock().unwrap().is_empty() {
        return None;
    }
    let (kind, life, position) = {
        let hook = HIT.lock().unwrap();
        let hook = hook.as_ref()?;
        (hook.kind, hook.life, hook.position)
    };
    let pointer = weapon::patchlib_field_get_pointer?;
    let life = pointer(life as Handle, npc).cast::<i32>();
    let kind = pointer(kind as Handle, npc).cast::<i32>();
    let position = pointer(position as Handle, npc).cast::<Position>();
    if life.is_null() || kind.is_null() || position.is_null() || life.read_unaligned() <= 0 {
        return None;
    }
    let owner = crate::npc::sound_owner(kind.read_unaligned())?;
    let position = position.read_unaligned();
    play(owner.as_ptr(), 0, position.x, position.y);
    Some(())
}

pub(super) fn shutdown() -> bool {
    let mut hook = HIT.lock().unwrap();
    if let Some(current) = hook.as_ref() {
        if !unsafe { weapon::patchlib_uninstall_hook.is_some_and(|remove| remove(current.id)) } {
            return false;
        }
        *hook = None;
    }
    true
}

fn has_sound(owner: &CStr, cue: c_int) -> bool {
    sounds()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .is_some_and(|bank| bank.contains_key(&cue))
}

#[no_mangle]
static mut terraria_audio_manager_stop_all: Option<unsafe extern "C" fn(*mut Audio)> = None;

// TEF stops voices asynchronously. Keep retired clip pointers valid while its
// mixer can still hold them, and reuse the allocation if the mod reloads.
pub(super) fn remove(owner: &CStr) {
    let mut sounds = sounds().lock().unwrap();
    if let Some(bank) = sounds.remove(owner.to_bytes()) {
        let mut retired = retired().lock().unwrap();
        for (cue, mut clip) in bank {
            unsafe {
                if let Some(stop) = terraria_audio_manager_stop_all {
                    stop(&mut clip.audio);
                }
            }
            retired
                .entry((owner.to_bytes().to_vec(), cue))
                .or_default()
                .push(clip);
        }
    }
}

type Retired = HashMap<(Vec<u8>, c_int), Vec<Box<Clip>>>;
fn retired() -> &'static Mutex<Retired> {
    static RETIRED: OnceLock<Mutex<Retired>> = OnceLock::new();
    RETIRED.get_or_init(Default::default)
}

#[no_mangle]
static mut terraria_audio_manager_stop: Option<unsafe extern "C" fn(i32)> = None;
#[no_mangle]
static mut terraria_audio_manager_set_volume: Option<unsafe extern "C" fn(i32, f32)> = None;
#[no_mangle]
static mut terraria_audio_manager_is_playing: Option<unsafe extern "C" fn(i32) -> bool> = None;

static EVENT_VOICE: Mutex<Option<(Vec<u8>, i32)>> = Mutex::new(None);

pub(super) fn stop_event_music() {
    if let Some((_, voice)) = EVENT_VOICE.lock().unwrap().take() {
        unsafe { terraria_audio_manager_stop.unwrap()(voice) };
    }
}

pub(super) unsafe fn event_music(owner: &[u8], volume: f32) -> bool {
    let mut voice = EVENT_VOICE.lock().unwrap();
    let mut sounds = sounds().lock().unwrap();
    let Some(clip) = sounds.get_mut(owner).and_then(|bank| bank.get_mut(&8)) else {
        return false;
    };
    if let Some((current, id)) = voice.as_ref() {
        if current.as_slice() == owner && terraria_audio_manager_is_playing.unwrap()(*id) {
            terraria_audio_manager_set_volume.unwrap()(*id, volume);
            return true;
        }
        if current.as_slice() != owner {
            terraria_audio_manager_stop.unwrap()(*id);
        }
        *voice = None;
    }
    if volume <= 0.0 {
        return true;
    }
    let id = terraria_audio_manager_play_at.unwrap()(&mut clip.audio, volume, 1.0, -1.0, -1.0);
    if id < 0 {
        return false;
    }
    *voice = Some((owner.to_vec(), id));
    true
}
