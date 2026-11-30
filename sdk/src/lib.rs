use std::{
    ffi::{c_char, c_int, CStr},
    marker::PhantomData,
    path::Path,
};

pub const ABI_VERSION: c_int = 24;

#[repr(C)]
pub struct RawContext {
    pub abi_version: c_int,
    pub mod_id: *const c_char,
    pub private_dir: *const c_char,
    pub logs_dir: *const c_char,
    pub log: unsafe extern "C" fn(*const c_char, c_int, *const u8, usize) -> c_int,
    pub register_stack_weapon:
        unsafe extern "C" fn(*const c_char, *const c_char, *const StackWeapon) -> c_int,
    pub add_recipe:
        unsafe extern "C" fn(*const c_char, c_int, c_int, *const Ingredient, usize, c_int) -> c_int,
    pub register_npc: unsafe extern "C" fn(*const c_char, *const c_char, *const RawNpc) -> c_int,
    pub register_extended_npc: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const RawNpc,
        *const NpcOptions,
    ) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV5 {
    pub base: RawContext,
    pub set_town_dialogue:
        unsafe extern "C" fn(*const c_char, *const *const c_char, usize) -> c_int,
}
#[doc(hidden)]
#[repr(C)]
pub struct RawContextV6 {
    pub base: RawContextV5,
    pub set_town_arrival: unsafe extern "C" fn(*const c_char, c_int) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV7 {
    pub base: RawContextV6,
    pub set_town_shop: unsafe extern "C" fn(*const c_char, *const ShopOffer, usize) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV8 {
    pub base: RawContextV7,
    pub set_town_preferences:
        unsafe extern "C" fn(*const c_char, *const RawTownPreference, usize) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV9 {
    pub base: RawContextV8,
    pub set_npc_attack: unsafe extern "C" fn(*const c_char, *const RawNpcAttack) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV10 {
    pub base: RawContextV9,
    pub set_boss_dash: unsafe extern "C" fn(*const c_char, *const BossDash) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV11 {
    pub base: RawContextV10,
    pub set_npc_action: unsafe extern "C" fn(*const c_char, *const RawNpcAction) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV12 {
    pub base: RawContextV11,
    pub set_npc_chain: unsafe extern "C" fn(*const c_char, *const RawNpcChain) -> c_int,
    pub set_boss_laser: unsafe extern "C" fn(*const c_char, *const BossLaser) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV13 {
    pub base: RawContextV12,
    pub set_beam_pattern:
        unsafe extern "C" fn(*const c_char, *const BeamLine, usize, c_int) -> c_int,
    pub set_boss_parts: unsafe extern "C" fn(*const c_char, *const BossPart, usize) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV14 {
    pub base: RawContextV13,
    pub set_boss_health_bar: unsafe extern "C" fn(*const c_char, c_int) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV15 {
    pub base: RawContextV14,
    pub configure_sound:
        unsafe extern "C" fn(*const c_char, c_int, *const i16, usize, c_int) -> c_int,
    pub play_sound: unsafe extern "C" fn(*const c_char, c_int, f32, f32) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV16 {
    pub base: RawContextV15,
    pub register_tool: unsafe extern "C" fn(*const c_char, *const c_char, *const RawTool) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV17 {
    pub base: RawContextV16,
    pub register_event:
        unsafe extern "C" fn(*const c_char, *const c_char, *const EventOptions) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV18 {
    pub base: RawContextV17,
    pub set_event_rules: unsafe extern "C" fn(*const c_char, *const EventRules) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV19 {
    pub base: RawContextV18,
    pub set_event_end: unsafe extern "C" fn(*const c_char, c_int, EventEndCondition) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV20 {
    pub base: RawContextV19,
    pub set_event_visuals: unsafe extern "C" fn(*const c_char, c_int) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV21 {
    pub base: RawContextV20,
    pub set_event_icon:
        unsafe extern "C" fn(*const c_char, c_int, c_int, *const u8, usize) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV22 {
    pub base: RawContextV21,
    pub register_item:
        unsafe extern "C" fn(*const c_char, *const c_char, *const RawItemSpec) -> c_int,
    pub add_item_recipe: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        *const RawItemIngredient,
        usize,
        c_int,
    ) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV23 {
    pub base: RawContextV22,
    pub set_item_attack:
        unsafe extern "C" fn(*const c_char, *const c_char, *const ItemAttack) -> c_int,
    pub set_item_equipment:
        unsafe extern "C" fn(*const c_char, *const c_char, *const ItemEquipment) -> c_int,
    pub set_accessory_texture: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        c_int,
        c_int,
        *const u8,
        usize,
    ) -> c_int,
    pub set_armor_texture: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        c_int,
        c_int,
        *const u8,
        usize,
    ) -> c_int,
    pub set_armor_set: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        EquipBonus,
    ) -> c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawContextV24 {
    pub base: RawContextV23,
    pub register_projectile:
        unsafe extern "C" fn(*const c_char, *const RawPlayerProjectile) -> c_int,
    pub bind_projectile:
        unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, c_int) -> c_int,
    pub set_equip_effect: unsafe extern "C" fn(*const c_char, *const c_char, EquipEffect) -> c_int,
    pub set_armor_set_effect: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        EquipEffect,
    ) -> c_int,
    pub set_ammo_group:
        unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, c_int) -> c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EquipFrame {
    pub life: c_int,
    pub max_life: c_int,
    pub mana: c_int,
    pub max_mana: c_int,
    pub is_night: bool,
    pub bonus: EquipBonus,
}

pub type EquipEffect = extern "C" fn(&mut EquipFrame);

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProjectileBehavior {
    Custom = 0,
    Flail = 1,
    Minion = 2,
    Beam = 3,
    Boomerang = 4,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum ProjectileTrigger {
    NormalUse = 0,
    Release = 1,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProjectileFrame {
    pub x: f32,
    pub y: f32,
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub owner_x: f32,
    pub owner_y: f32,
    pub aim_x: f32,
    pub aim_y: f32,
    pub damage: c_int,
    pub time_left: c_int,
    pub holding_use: bool,
    pub despawn: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProjectileHit {
    pub npc_id: c_int,
    pub damage: c_int,
    pub critical: bool,
    /// Set both values to apply a native debuff to the target.
    pub buff_id: c_int,
    pub buff_ticks: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProjectileOptions {
    pub behavior: ProjectileBehavior,
    pub lifetime: c_int,
    pub penetrate: c_int,
    pub hit_cooldown: c_int,
    pub tile_collide: bool,
    /// Maximum flight/return range, minion targeting range or beam length.
    pub range: f32,
    /// Beam hit and drawing width in pixels.
    pub beam_width: f32,
    pub on_tick: Option<extern "C" fn(&mut ProjectileFrame)>,
    pub on_hit: Option<extern "C" fn(&mut ProjectileHit)>,
}

impl Default for ProjectileOptions {
    fn default() -> Self {
        Self {
            behavior: ProjectileBehavior::Custom,
            lifetime: 240,
            penetrate: 1,
            hit_cooldown: 15,
            tile_collide: true,
            range: 320.0,
            beam_width: 14.0,
            on_tick: None,
            on_hit: None,
        }
    }
}

#[doc(hidden)]
#[repr(C)]
pub struct RawPlayerProjectile {
    pub name: *const c_char,
    pub width: c_int,
    pub height: c_int,
    pub rgba: *const u8,
    pub len: usize,
    pub options: ProjectileOptions,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum AttackClass {
    Melee = 0,
    Ranged = 1,
    Magic = 2,
    Summon = 3,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum AttackPhase {
    Pressed = 0,
    Held = 1,
    Released = 2,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttackInput {
    pub phase: AttackPhase,
    pub held_ticks: c_int,
    pub aim_x: f32,
    pub aim_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemAttack {
    pub class: AttackClass,
    pub damage: c_int,
    pub knockback: f32,
    /// Native projectile ID. Set zero for a contact-only weapon.
    pub projectile: c_int,
    pub shoot_speed: f32,
    /// Native ammo category (useAmmo). Zero means no ammo required.
    pub use_ammo: c_int,
    /// Native ammo category for this item when it is used as ammunition.
    pub ammo: c_int,
    pub mana: c_int,
    pub channel: bool,
    pub hide_item: bool,
    pub no_contact_damage: bool,
    pub on_input: Option<extern "C" fn(AttackInput)>,
}

impl Default for ItemAttack {
    fn default() -> Self {
        Self {
            class: AttackClass::Melee,
            damage: 0,
            knockback: 0.0,
            projectile: 0,
            shoot_speed: 0.0,
            use_ammo: 0,
            ammo: 0,
            mana: 0,
            channel: false,
            hide_item: false,
            no_contact_damage: false,
            on_input: None,
        }
    }
}

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EquipmentSlot {
    Head = 0,
    Body = 1,
    Legs = 2,
    Accessory = 3,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum AccessoryLayer {
    Back = 0,
    Front = 1,
    Neck = 2,
    Face = 3,
    HandOn = 4,
    HandOff = 5,
    Waist = 6,
    Shield = 7,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum ArmorTextureLayer {
    Head = 0,
    Body = 1,
    BodyComposite = 2,
    FemaleBody = 3,
    Arms = 4,
    Legs = 5,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EquipBonus {
    pub defense: c_int,
    pub life_regen: c_int,
    pub max_mana: c_int,
    pub max_minions: c_int,
    /// 0.10 adds ten percent movement speed.
    pub move_speed: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemEquipment {
    pub slot: EquipmentSlot,
    /// Native equipment appearance slot for head/body/legs; ignored for accessories.
    pub appearance: c_int,
    pub defense: c_int,
    pub bonus: EquipBonus,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemUse {
    pub item_id: c_int,
    pub player_x: f32,
    pub player_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemOptions {
    pub max_stack: c_int,
    pub value: c_int,
    pub rarity: c_int,
    pub research_count: c_int,
    pub material: bool,
    pub consumable: bool,
    pub potion: bool,
    pub auto_reuse: bool,
    pub use_style: u8,
    pub use_ticks: c_int,
    pub heal_life: c_int,
    pub heal_mana: c_int,
    pub buff_id: c_int,
    pub buff_ticks: c_int,
    pub melee_damage: c_int,
    pub knockback: f32,
}

impl Default for ItemOptions {
    fn default() -> Self {
        Self {
            max_stack: 1,
            value: 0,
            rarity: 0,
            research_count: 1,
            material: false,
            consumable: false,
            potion: false,
            auto_reuse: false,
            use_style: 0,
            use_ticks: 20,
            heal_life: 0,
            heal_mana: 0,
            buff_id: 0,
            buff_ticks: 0,
            melee_damage: 0,
            knockback: 0.0,
        }
    }
}

pub struct ItemSpec<'a> {
    pub name: &'a CStr,
    pub display: &'a CStr,
    pub tooltip: Option<&'a CStr>,
    pub width: c_int,
    pub height: c_int,
    /// Top-to-bottom, tightly packed RGBA8.
    pub rgba: &'a [u8],
    pub options: ItemOptions,
    pub on_use: Option<extern "C" fn(ItemUse)>,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawItemSpec {
    pub name: *const c_char,
    pub display: *const c_char,
    pub tooltip: *const c_char,
    pub width: c_int,
    pub height: c_int,
    pub rgba: *const u8,
    pub len: usize,
    pub options: ItemOptions,
    pub on_use: Option<extern "C" fn(ItemUse)>,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum EventVisuals {
    Default = 0,
    BloodMoon = 1,
    PumpkinMoon = 2,
    Eclipse = 3,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum EventEndMode {
    ClearWaves = 0,
    Survive = 1,
    ScoreFinalWave = 2,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventProgress {
    pub environment: EventEnvironment,
    pub elapsed_ticks: u64,
    pub wave: c_int,
    pub total_kills: c_int,
    pub score: c_int,
}

pub type EventEndCondition = extern "C" fn(EventProgress) -> bool;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventEnvironment {
    pub manual: bool,
    pub is_night: bool,
    pub hardmode: bool,
    pub eye_defeated: bool,
    pub max_health: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventRules {
    pub show_waves: bool,
    pub can_start: Option<extern "C" fn(EventEnvironment) -> bool>,
    /// Overrides the configured random chance. Returns 0 to 10,000.
    pub random_chance: Option<extern "C" fn(EventEnvironment) -> c_int>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventOptions {
    pub waves: c_int,
    pub enemies_per_wave: c_int,
    pub wave_timeout_ticks: c_int,
    pub random_interval_ticks: c_int,
    /// 0 disables random starts; 10,000 always passes an eligible roll.
    pub random_chance_per_10k: c_int,
    /// 1 limits random starts to night. Manual starts can occur at any time.
    pub random_night_only: c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawTool {
    pub name: *const c_char,
    pub display: *const c_char,
    pub pixels: *const u8,
    pub kind: c_int,
    pub power: c_int,
}

/// Mining and axe power use percentages. Hammer power uses the same scale.
#[repr(i32)]
#[derive(Clone, Copy)]
pub enum ToolKind {
    Pickaxe = 0,
    Axe = 1,
    Hammer = 2,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum SoundCue {
    NpcHit = 0,
    NpcDeath = 1,
    ItemUse = 2,
    Manual = 3,
    LaserWindup = 4,
    LaserFire = 5,
    LaserEnd = 6,
    LaserHit = 7,
    /// A loop controlled by the registered world event and the music slider.
    EventMusic = 8,
}

#[repr(i32)]
#[derive(Clone, Copy)]
pub enum BossHealthBar {
    HeadOnly = 0,
    EncounterTotal = 1,
}

/// A world-space line relative to where the target was when the attack began.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BeamLine {
    pub start: NpcVector,
    pub end: NpcVector,
    pub width: f32,
    pub damage: c_int,
    pub delay_ticks: c_int,
    pub warning_ticks: c_int,
    pub active_ticks: c_int,
}

/// One independently hurt member. The ID is the package of its NPC mod.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BossPart {
    #[doc(hidden)]
    pub(crate) package: *const c_char,
    pub offset: NpcVector,
    pub attached: bool,
}

impl BossPart {
    pub fn new(package: &'static CStr, offset: NpcVector, attached: bool) -> Self {
        Self {
            package: package.as_ptr(),
            offset,
            attached,
        }
    }

    #[doc(hidden)]
    pub fn package_ptr(self) -> *const c_char {
        self.package
    }
}

/// A charge-up beam with line collision. The sweep is centered on the player's position at windup.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BossLaser {
    pub length: f32,
    pub width: f32,
    pub sweep_degrees: f32,
    pub damage: c_int,
    pub windup_ticks: c_int,
    pub active_ticks: c_int,
    pub cooldown_ticks: c_int,
    pub at_or_below_health_percent: c_int,
}

#[derive(Clone, Copy)]
#[repr(i32)]
pub enum SegmentHealth {
    Independent = 0,
    SharedWithHead = 1,
}

pub struct NpcChain<'a> {
    /// Package ID of a mod registering the body segment as a hostile NPC.
    pub segment_mod: &'a CStr,
    pub segments: c_int,
    /// Center-to-center spacing, in world pixels.
    pub spacing: f32,
    pub health: SegmentHealth,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawNpcChain {
    pub segment_mod: *const c_char,
    pub segments: c_int,
    pub spacing: f32,
    pub health: c_int,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct NpcVector {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct NpcEnvironment {
    pub is_night: bool,
    /// The player's active shopping biomes, using TownBiome as bit indices.
    pub biomes: u32,
}

impl NpcEnvironment {
    pub fn in_biome(self, biome: TownBiome) -> bool {
        self.biomes & (1 << biome as u32) != 0
    }
}

#[repr(C)]
pub struct NpcActionFrame {
    pub state: [i32; 8],
    pub position: NpcVector,
    pub target: NpcVector,
    pub has_target: bool,
    pub environment: NpcEnvironment,
    pub life: c_int,
    pub life_max: c_int,
    pub collided_x: bool,
    pub collided_y: bool,
    pub velocity: NpcVector,
    pub rotation: f32,
    pub facing: c_int,
    pub frame: c_int,
    pub no_gravity: bool,
    pub no_tile_collide: bool,
    pub contact_damage: c_int,
    pub allow_pattern_fire: bool,
    /// Request one configured companion at this offset, up to the configured live cap.
    pub spawn_companion: bool,
    pub spawn_offset: NpcVector,
    /// Leave the world without a kill or loot roll.
    pub despawn: bool,
}

pub type NpcActionCallback = extern "C" fn(&mut NpcActionFrame);
pub type NpcSummonRule = extern "C" fn(NpcEnvironment) -> bool;

pub struct NpcAnimation<'a> {
    /// RGBA frames stacked vertically.
    pub rgba: &'a [u8],
    pub frame_width: c_int,
    pub frame_height: c_int,
    pub frames: c_int,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawNpcAction {
    pub callback: NpcActionCallback,
    pub summon_rule: Option<NpcSummonRule>,
    pub companion: *const c_char,
    pub companion_cap: c_int,
    pub pixels: *const u8,
    pub pixel_count: usize,
    pub width: c_int,
    pub height: c_int,
    pub frames: c_int,
}

/// Timed charge toward the player. Damage is applied by the game's NPC collision.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BossDash {
    pub range: f32,
    pub speed: f32,
    pub contact_damage: c_int,
    pub windup_ticks: c_int,
    pub charge_ticks: c_int,
    pub cooldown_ticks: c_int,
}

/// Pointed projectile attack. Town residents target hostile NPCs; enemies target the local player.
pub struct NpcAttack<'a> {
    pub rgba: &'a [u8; 12 * 12 * 4],
    pub damage: c_int,
    pub speed: f32,
    pub range: f32,
    pub interval_ticks: c_int,
    /// A boss can use a shorter interval below half health.
    pub enraged_interval_ticks: Option<c_int>,
    pub shots: c_int,
    /// Angle between adjacent shots, in degrees.
    pub spread_degrees: f32,
}

#[doc(hidden)]
#[repr(C)]
pub struct RawNpcAttack {
    pub pixels: *const u8,
    pub damage: c_int,
    pub speed: f32,
    pub range: f32,
    pub interval_ticks: c_int,
    pub enraged_interval_ticks: c_int,
    pub shots: c_int,
    pub spread_degrees: f32,
}

#[derive(Clone, Copy)]
#[repr(i32)]
pub enum Affection {
    Love = 100,
    Like = 50,
    Dislike = -50,
    Hate = -100,
}

#[derive(Clone, Copy)]
#[repr(i32)]
pub enum TownBiome {
    Forest,
    Snow,
    Desert,
    Jungle,
    Ocean,
    Underground,
    Hallow,
    Mushroom,
}

pub enum TownPreference<'a> {
    Npc(c_int, Affection),
    ModNpc(&'a CStr, Affection),
    Biome(TownBiome, Affection),
}

#[doc(hidden)]
#[repr(C)]
pub struct RawTownPreference {
    pub kind: c_int,
    pub target: c_int,
    pub owner: *const c_char,
    pub affection: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShopOffer {
    pub item: c_int,
    /// Base price per item, in copper coins.
    pub copper: c_int,
}

#[derive(Clone, Copy)]
#[repr(i32)]
pub enum TownArrival {
    EmptyHouse = 1,
    EyeOfCthulhuDefeated = 2,
}
/// Horizontal AI input for an optional NPC update callback.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NpcMotion {
    pub life: c_int,
    pub life_max: c_int,
    pub velocity_x: f32,
    pub velocity_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NpcOptions {
    pub boss: bool,
    pub town: bool,
    /// Spawn once near the local player during the natural spawn cycle.
    pub spawn_once_per_world: bool,
    pub loot_item: c_int,
    pub loot_count: c_int,
    /// Runs after vanilla AI. Return the desired horizontal velocity.
    pub ai: Option<extern "C" fn(NpcMotion) -> f32>,
}

#[repr(C)]
pub struct RawNpc {
    pub name: *const c_char,
    pub display: *const c_char,
    pub pixels: *const u8,
    pub life: c_int,
    pub damage: c_int,
    pub defense: c_int,
}

/// A single-frame NPC using Terraria's vanilla slime AI.
pub struct SlimeNpc<'a> {
    pub name: &'a CStr,
    pub display: &'a CStr,
    pub rgba: &'a [u8; 32 * 32 * 4],
    pub life: c_int,
    pub damage: c_int,
    pub defense: c_int,
}

#[repr(C)]
pub struct StackWeapon {
    pub name: *const c_char,
    pub display: *const c_char,
    pub item_pixels: *const u8,
    pub bolt_pixels: *const u8,
    pub damage: c_int,
    pub threshold: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ingredient {
    pub item: c_int,
    pub count: c_int,
}

pub enum ItemIngredient<'a> {
    Vanilla { item: c_int, count: c_int },
    Custom { name: &'a CStr, count: c_int },
}

#[doc(hidden)]
#[repr(C)]
pub struct RawItemIngredient {
    pub name: *const c_char,
    pub item: c_int,
    pub count: c_int,
}

pub struct Recipe<'a> {
    pub result: c_int,
    pub count: c_int,
    pub ingredients: &'a [Ingredient],
    pub station: Option<c_int>,
}

pub struct Context<'a> {
    raw: &'a RawContext,
    extended: *const RawContextV5,
    _thread: PhantomData<*mut ()>,
}

#[repr(i32)]
pub enum Level {
    Info = 0,
    Warn = 1,
    Error = 2,
}

impl<'a> Context<'a> {
    /// Register a slime NPC and a craftable item to summon it in single-player.
    pub fn register_slime(&self, npc: SlimeNpc<'_>) -> Result<(), &'static str> {
        self.register_npc(npc, &NpcOptions::default())
    }

    pub fn register_npc(
        &self,
        npc: SlimeNpc<'_>,
        options: &NpcOptions,
    ) -> Result<(), &'static str> {
        let spec = RawNpc {
            name: npc.name.as_ptr(),
            display: npc.display.as_ptr(),
            pixels: npc.rgba.as_ptr(),
            life: npc.life,
            damage: npc.damage,
            defense: npc.defense,
        };
        match unsafe {
            (self.raw.register_extended_npc)(self.raw.mod_id, self.raw.logs_dir, &spec, options)
        } {
            0 => Ok(()),
            -2 => Err("invalid slime NPC"),
            _ => Err("NPC registration failed; see the preceding log entry"),
        }
    }

    /// Set the lines spoken by this mod's registered town NPC, in rotation.
    pub fn set_town_dialogue(&self, lines: &[&CStr]) -> Result<(), &'static str> {
        if self.raw.abi_version < 5 {
            return Err("custom town dialogue requires RustLoader SDK ABI 5");
        }
        let lines: Vec<_> = lines.iter().map(|line| line.as_ptr()).collect();
        let extension = unsafe { &*self.extended };
        match unsafe { (extension.set_town_dialogue)(self.raw.mod_id, lines.as_ptr(), lines.len()) }
        {
            0 => Ok(()),
            _ => Err("could not set town dialogue for this mod's NPC"),
        }
    }
    /// Let the registered town NPC arrive during the single-player housing scan.
    pub fn set_town_arrival(&self, condition: TownArrival) -> Result<(), &'static str> {
        if self.raw.abi_version < 6 {
            return Err("conditional town arrival requires RustLoader SDK ABI 6");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV6>() };
        match unsafe { (extension.set_town_arrival)(self.raw.mod_id, condition as c_int) } {
            0 => Ok(()),
            _ => Err("could not enable conditional arrival for this town NPC"),
        }
    }
    /// Set the registered town NPC's offers in the native coin shop.
    pub fn set_town_shop(&self, offers: &[ShopOffer]) -> Result<(), &'static str> {
        if self.raw.abi_version < 7 {
            return Err("custom town shops require RustLoader SDK ABI 7");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV7>() };
        match unsafe { (extension.set_town_shop)(self.raw.mod_id, offers.as_ptr(), offers.len()) } {
            0 => Ok(()),
            _ => Err("could not enable the registered town NPC's shop"),
        }
    }

    /// Set likes and dislikes for the town NPC registered by this mod.
    /// ModNpc takes the package ID of the mod that owns the other NPC.
    pub fn set_town_preferences(
        &self,
        preferences: &[TownPreference<'_>],
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 8 {
            return Err("town preferences require RustLoader SDK ABI 8");
        }
        let raw: Vec<_> = preferences
            .iter()
            .map(|preference| {
                let (kind, target, owner, affection) = match *preference {
                    TownPreference::Npc(id, level) => (0, id, std::ptr::null(), level),
                    TownPreference::ModNpc(owner, level) => (1, 0, owner.as_ptr(), level),
                    TownPreference::Biome(biome, level) => {
                        (2, biome as c_int, std::ptr::null(), level)
                    }
                };
                RawTownPreference {
                    kind,
                    target,
                    owner,
                    affection: affection as c_int,
                }
            })
            .collect();
        let extension = unsafe { &*self.extended.cast::<RawContextV8>() };
        match unsafe { (extension.set_town_preferences)(self.raw.mod_id, raw.as_ptr(), raw.len()) }
        {
            0 => Ok(()),
            _ => Err("could not set town NPC preferences"),
        }
    }

    pub fn set_npc_attack(&self, attack: NpcAttack<'_>) -> Result<(), &'static str> {
        if self.raw.abi_version < 9 {
            return Err("custom NPC attacks require RustLoader SDK ABI 9");
        }
        let raw = RawNpcAttack {
            pixels: attack.rgba.as_ptr(),
            damage: attack.damage,
            speed: attack.speed,
            range: attack.range,
            interval_ticks: attack.interval_ticks,
            enraged_interval_ticks: attack
                .enraged_interval_ticks
                .unwrap_or(attack.interval_ticks),
            shots: attack.shots,
            spread_degrees: attack.spread_degrees,
        };
        let extension = unsafe { &*self.extended.cast::<RawContextV9>() };
        match unsafe { (extension.set_npc_attack)(self.raw.mod_id, &raw) } {
            0 => Ok(()),
            _ => Err("could not set the registered NPC's attack"),
        }
    }

    pub fn set_boss_dash(&self, dash: &BossDash) -> Result<(), &'static str> {
        if self.raw.abi_version < 10 {
            return Err("Boss dash requires RustLoader SDK ABI 10");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV10>() };
        match unsafe { (extension.set_boss_dash)(self.raw.mod_id, dash) } {
            0 => Ok(()),
            _ => Err("could not configure the registered Boss's dash"),
        }
    }

    /// Install a per-NPC action callback. The optional companion refers to another mod's package ID.
    pub fn set_npc_action(
        &self,
        callback: NpcActionCallback,
        animation: Option<NpcAnimation<'_>>,
        companion: Option<(&CStr, c_int)>,
        summon_rule: Option<NpcSummonRule>,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 11 {
            return Err("custom NPC actions require RustLoader SDK ABI 11");
        }
        let (pixels, pixel_count, width, height, frames) =
            animation.map_or((std::ptr::null(), 0, 32, 32, 1), |animation| {
                (
                    animation.rgba.as_ptr(),
                    animation.rgba.len(),
                    animation.frame_width,
                    animation.frame_height,
                    animation.frames,
                )
            });
        let (companion, companion_cap) =
            companion.map_or((std::ptr::null(), 0), |(id, cap)| (id.as_ptr(), cap));
        let raw = RawNpcAction {
            callback,
            summon_rule,
            companion,
            companion_cap,
            pixels,
            pixel_count,
            width,
            height,
            frames,
        };
        let extension = unsafe { &*self.extended.cast::<RawContextV11>() };
        match unsafe { (extension.set_npc_action)(self.raw.mod_id, &raw) } {
            0 => Ok(()),
            _ => Err("could not set the registered NPC's action callback"),
        }
    }

    /// Attach a chain of body NPCs to the Boss registered by this mod.
    pub fn set_npc_chain(&self, chain: NpcChain<'_>) -> Result<(), &'static str> {
        if self.raw.abi_version < 12 {
            return Err("segmented NPCs require RustLoader SDK ABI 12");
        }
        let raw = RawNpcChain {
            segment_mod: chain.segment_mod.as_ptr(),
            segments: chain.segments,
            spacing: chain.spacing,
            health: chain.health as c_int,
        };
        let extension = unsafe { &*self.extended.cast::<RawContextV12>() };
        match unsafe { (extension.set_npc_chain)(self.raw.mod_id, &raw) } {
            0 => Ok(()),
            _ => Err("could not configure the registered Boss's body segments"),
        }
    }

    pub fn set_boss_laser(&self, laser: &BossLaser) -> Result<(), &'static str> {
        if self.raw.abi_version < 12 {
            return Err("Boss lasers require RustLoader SDK ABI 12");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV12>() };
        match unsafe { (extension.set_boss_laser)(self.raw.mod_id, laser) } {
            0 => Ok(()),
            _ => Err("could not configure the registered Boss's laser"),
        }
    }

    pub fn set_beam_pattern(
        &self,
        lines: &[BeamLine],
        cooldown_ticks: c_int,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 13 {
            return Err("beam patterns require RustLoader SDK ABI 13");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV13>() };
        match unsafe {
            (extension.set_beam_pattern)(
                self.raw.mod_id,
                lines.as_ptr(),
                lines.len(),
                cooldown_ticks,
            )
        } {
            0 => Ok(()),
            _ => Err("could not configure NPC beam pattern"),
        }
    }

    pub fn set_boss_parts(&self, parts: &[BossPart]) -> Result<(), &'static str> {
        if self.raw.abi_version < 13 {
            return Err("Boss parts require RustLoader SDK ABI 13");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV13>() };
        match unsafe { (extension.set_boss_parts)(self.raw.mod_id, parts.as_ptr(), parts.len()) } {
            0 => Ok(()),
            _ => Err("could not configure independently hurt Boss parts"),
        }
    }

    /// Select how independently hurt encounter members contribute to the boss bar.
    /// Copies interleaved 48 kHz signed PCM. Use one or two channels.
    pub fn set_sound(&self, cue: SoundCue, pcm: &[i16], channels: i32) -> Result<(), &'static str> {
        if self.raw.abi_version < 15
            || (cue as i32 == SoundCue::EventMusic as i32 && self.raw.abi_version < 18)
        {
            return Err("this sound cue requires a newer RustLoader SDK ABI");
        }
        let extension = unsafe { &*(std::ptr::from_ref(self.raw).cast::<RawContextV15>()) };
        match unsafe {
            (extension.configure_sound)(
                self.raw.mod_id,
                cue as i32,
                pcm.as_ptr(),
                pcm.len(),
                channels,
            )
        } {
            0 => Ok(()),
            _ => Err("could not configure custom sound"),
        }
    }

    /// Plays a configured cue. Pass (-1.0, -1.0) for a non-positional sound.
    pub fn play_sound(&self, cue: SoundCue, x: f32, y: f32) -> Result<(), &'static str> {
        if self.raw.abi_version < 15 {
            return Err("custom sound requires RustLoader SDK ABI 15");
        }
        let extension = unsafe { &*(std::ptr::from_ref(self.raw).cast::<RawContextV15>()) };
        match unsafe { (extension.play_sound)(self.raw.mod_id, cue as i32, x, y) } {
            0 => Ok(()),
            _ => Err("could not play custom sound"),
        }
    }

    pub fn set_boss_health_bar(&self, mode: BossHealthBar) -> Result<(), &'static str> {
        if self.raw.abi_version < 14 {
            return Err("Boss health bars require RustLoader SDK ABI 14");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV14>() };
        match unsafe { (extension.set_boss_health_bar)(self.raw.mod_id, mode as c_int) } {
            0 => Ok(()),
            _ => Err("could not configure the Boss health bar"),
        }
    }

    /// Register one stack weapon per mod during initialization.
    /// Registers a custom tool. Configure SoundCue::ItemUse to give it a use sound.
    pub fn register_tool(
        &self,
        name: &CStr,
        display: &CStr,
        rgba: &[u8; 32 * 32 * 4],
        kind: ToolKind,
        power: c_int,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 16 {
            return Err("custom tools require RustLoader SDK ABI 16");
        }
        let extension = unsafe { &*(std::ptr::from_ref(self.raw).cast::<RawContextV16>()) };
        let spec = RawTool {
            name: name.as_ptr(),
            display: display.as_ptr(),
            pixels: rgba.as_ptr(),
            kind: kind as c_int,
            power,
        };
        match unsafe { (extension.register_tool)(self.raw.mod_id, self.raw.logs_dir, &spec) } {
            0 => Ok(()),
            _ => Err("custom tool registration failed"),
        }
    }

    /// Uses this mod's hostile non-boss NPC for each wave.
    /// Using its summon item starts the event instead of spawning one NPC.
    pub fn register_event(&self, name: &CStr, options: EventOptions) -> Result<(), &'static str> {
        if self.raw.abi_version < 17 {
            return Err("world events require RustLoader SDK ABI 17");
        }
        let extension = unsafe { &*self.extended.cast::<RawContextV17>() };
        match unsafe { (extension.register_event)(self.raw.mod_id, name.as_ptr(), &options) } {
            0 => Ok(()),
            _ => Err("could not register world event"),
        }
    }

    /// Configure an event after registering it.
    pub fn set_event_rules(&self, rules: EventRules) -> Result<(), &'static str> {
        if self.raw.abi_version < 18 {
            return Err("custom event rules require RustLoader SDK ABI 18");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV18>() };
        match unsafe { (api.set_event_rules)(self.raw.mod_id, &rules) } {
            0 => Ok(()),
            _ => Err("could not configure world event"),
        }
    }

    /// An optional extra ending condition for normal waves, or the ending
    /// condition for a survival event or an endless final score wave.
    pub fn set_event_end(
        &self,
        mode: EventEndMode,
        condition: EventEndCondition,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 19 {
            return Err("custom event endings require RustLoader SDK ABI 19");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV19>() };
        match unsafe { (api.set_event_end)(self.raw.mod_id, mode as c_int, condition) } {
            0 => Ok(()),
            _ => Err("could not configure event ending"),
        }
    }

    /// Select a native sky effect for the duration of this custom event.
    pub fn set_event_visuals(&self, visuals: EventVisuals) -> Result<(), &'static str> {
        if self.raw.abi_version < 20 {
            return Err("custom event visuals require RustLoader SDK ABI 20");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV20>() };
        match unsafe { (api.set_event_visuals)(self.raw.mod_id, visuals as c_int) } {
            0 => Ok(()),
            _ => Err("could not configure event visuals"),
        }
    }

    /// Sets the left icon of the native event HUD. Supply tightly packed RGBA8 pixels.
    /// The texture may be up to 64 by 64 pixels; about 24 by 24 fits the native panel.
    pub fn set_event_icon(
        &self,
        width: c_int,
        height: c_int,
        rgba: &[u8],
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 21 {
            return Err("custom event icons require RustLoader SDK ABI 21");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV21>() };
        match unsafe {
            (api.set_event_icon)(self.raw.mod_id, width, height, rgba.as_ptr(), rgba.len())
        } {
            0 => Ok(()),
            _ => Err("could not configure event icon"),
        }
    }

    /// Registers a named item. A mod may register multiple items.
    pub fn register_item(&self, item: ItemSpec<'_>) -> Result<(), &'static str> {
        if self.raw.abi_version < 22 {
            return Err("generic items require RustLoader SDK ABI 22");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV22>() };
        let spec = RawItemSpec {
            name: item.name.as_ptr(),
            display: item.display.as_ptr(),
            tooltip: item.tooltip.map_or(std::ptr::null(), CStr::as_ptr),
            width: item.width,
            height: item.height,
            rgba: item.rgba.as_ptr(),
            len: item.rgba.len(),
            options: item.options,
            on_use: item.on_use,
        };
        match unsafe { (api.register_item)(self.raw.mod_id, self.raw.logs_dir, &spec) } {
            0 => Ok(()),
            _ => Err("could not register item"),
        }
    }

    /// Adds a recipe for a named item owned by this mod. The result ID is
    /// resolved when the game builds recipes, after the kernel assigns IDs.
    pub fn add_item_recipe(
        &self,
        item: &CStr,
        count: c_int,
        ingredients: &[ItemIngredient<'_>],
        station: Option<c_int>,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 22 {
            return Err("named item recipes require RustLoader SDK ABI 22");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV22>() };
        let raw: Vec<_> = ingredients
            .iter()
            .map(|ingredient| match *ingredient {
                ItemIngredient::Vanilla { item, count } => RawItemIngredient {
                    name: std::ptr::null(),
                    item,
                    count,
                },
                ItemIngredient::Custom { name, count } => RawItemIngredient {
                    name: name.as_ptr(),
                    item: 0,
                    count,
                },
            })
            .collect();
        match unsafe {
            (api.add_item_recipe)(
                self.raw.mod_id,
                item.as_ptr(),
                count,
                raw.as_ptr(),
                raw.len(),
                station.unwrap_or(-1),
            )
        } {
            0 => Ok(()),
            _ => Err("could not add item recipe"),
        }
    }

    pub fn set_item_attack(&self, item: &CStr, attack: ItemAttack) -> Result<(), &'static str> {
        if self.raw.abi_version < 23 {
            return Err("item attacks require RustLoader SDK ABI 23");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV23>() };
        match unsafe { (api.set_item_attack)(self.raw.mod_id, item.as_ptr(), &attack) } {
            0 => Ok(()),
            _ => Err("could not configure item attack"),
        }
    }

    pub fn set_item_equipment(
        &self,
        item: &CStr,
        equipment: ItemEquipment,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 23 {
            return Err("custom equipment requires RustLoader SDK ABI 23");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV23>() };
        match unsafe { (api.set_item_equipment)(self.raw.mod_id, item.as_ptr(), &equipment) } {
            0 => Ok(()),
            _ => Err("could not configure equipment"),
        }
    }

    /// Adds a bonus while the three named functional slots contain the specified items.
    pub fn set_armor_set(
        &self,
        head: &CStr,
        body: &CStr,
        legs: &CStr,
        bonus: EquipBonus,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 23 {
            return Err("armor sets require RustLoader SDK ABI 23");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV23>() };
        match unsafe {
            (api.set_armor_set)(
                self.raw.mod_id,
                head.as_ptr(),
                body.as_ptr(),
                legs.as_ptr(),
                bonus,
            )
        } {
            0 => Ok(()),
            _ => Err("could not configure armor set"),
        }
    }

    /// Replaces an appearance layer on this piece only. Use the same frame
    /// layout and dimensions as the selected native appearance.
    pub fn set_armor_texture(
        &self,
        item: &CStr,
        layer: ArmorTextureLayer,
        width: c_int,
        height: c_int,
        rgba: &[u8],
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 23 {
            return Err("armor textures require RustLoader SDK ABI 23");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV23>() };
        match unsafe {
            (api.set_armor_texture)(
                self.raw.mod_id,
                item.as_ptr(),
                layer as c_int,
                width,
                height,
                rgba.as_ptr(),
                rgba.len(),
            )
        } {
            0 => Ok(()),
            _ => Err("could not configure armor texture"),
        }
    }

    /// Sets a worn accessory texture using the native frame layout for the selected layer.
    pub fn set_accessory_texture(
        &self,
        item: &CStr,
        layer: AccessoryLayer,
        width: c_int,
        height: c_int,
        rgba: &[u8],
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 23 {
            return Err("accessory textures require RustLoader SDK ABI 23");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV23>() };
        match unsafe {
            (api.set_accessory_texture)(
                self.raw.mod_id,
                item.as_ptr(),
                layer as c_int,
                width,
                height,
                rgba.as_ptr(),
                rgba.len(),
            )
        } {
            0 => Ok(()),
            _ => Err("could not configure accessory texture"),
        }
    }

    pub fn register_projectile(
        &self,
        name: &CStr,
        width: c_int,
        height: c_int,
        rgba: &[u8],
        options: ProjectileOptions,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 24 {
            return Err("custom projectiles require RustLoader SDK ABI 24");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV24>() };
        let spec = RawPlayerProjectile {
            name: name.as_ptr(),
            width,
            height,
            rgba: rgba.as_ptr(),
            len: rgba.len(),
            options,
        };
        match unsafe { (api.register_projectile)(self.raw.mod_id, &spec) } {
            0 => Ok(()),
            _ => Err("could not register custom projectile"),
        }
    }

    /// Binds a projectile owned by this mod to a weapon or ammunition item.
    pub fn bind_item_projectile(
        &self,
        item: &CStr,
        projectile: &CStr,
        trigger: ProjectileTrigger,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 24 {
            return Err("custom projectiles require RustLoader SDK ABI 24");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV24>() };
        match unsafe {
            (api.bind_projectile)(
                self.raw.mod_id,
                item.as_ptr(),
                projectile.as_ptr(),
                trigger as c_int,
            )
        } {
            0 => Ok(()),
            _ => Err("could not bind custom projectile"),
        }
    }

    /// Binds an ammo item or a weapon to a named category owned by this mod.
    /// Set `is_ammunition` for supplies, or clear it for weapons that consume them.
    pub fn set_ammo_group(
        &self,
        item: &CStr,
        group: &CStr,
        is_ammunition: bool,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 24 {
            return Err("custom ammo groups require RustLoader SDK ABI 24");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV24>() };
        match unsafe {
            (api.set_ammo_group)(
                self.raw.mod_id,
                item.as_ptr(),
                group.as_ptr(),
                is_ammunition as c_int,
            )
        } {
            0 => Ok(()),
            _ => Err("could not set custom ammo group"),
        }
    }

    /// Runs once during functional equipment updates. Write the extra stats to `frame.bonus`.
    pub fn set_equip_effect(&self, item: &CStr, effect: EquipEffect) -> Result<(), &'static str> {
        if self.raw.abi_version < 24 {
            return Err("equipment callbacks require RustLoader SDK ABI 24");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV24>() };
        match unsafe { (api.set_equip_effect)(self.raw.mod_id, item.as_ptr(), effect) } {
            0 => Ok(()),
            _ => Err("could not set equipment effect"),
        }
    }

    /// Runs only while the complete named set occupies its functional slots.
    pub fn set_armor_set_effect(
        &self,
        head: &CStr,
        body: &CStr,
        legs: &CStr,
        effect: EquipEffect,
    ) -> Result<(), &'static str> {
        if self.raw.abi_version < 24 {
            return Err("equipment callbacks require RustLoader SDK ABI 24");
        }
        let api = unsafe { &*self.extended.cast::<RawContextV24>() };
        match unsafe {
            (api.set_armor_set_effect)(
                self.raw.mod_id,
                head.as_ptr(),
                body.as_ptr(),
                legs.as_ptr(),
                effect,
            )
        } {
            0 => Ok(()),
            _ => Err("could not set armor set effect"),
        }
    }

    pub fn register_stack_weapon(
        &self,
        name: &CStr,
        display: &CStr,
        item_rgba: &[u8; 32 * 32 * 4],
        bolt_rgba: &[u8; 12 * 12 * 4],
        damage: c_int,
        threshold: c_int,
    ) -> Result<(), &'static str> {
        let spec = StackWeapon {
            name: name.as_ptr(),
            display: display.as_ptr(),
            item_pixels: item_rgba.as_ptr(),
            bolt_pixels: bolt_rgba.as_ptr(),
            damage,
            threshold,
        };
        match unsafe { (self.raw.register_stack_weapon)(self.raw.mod_id, self.raw.logs_dir, &spec) }
        {
            0 => Ok(()),
            -2 => Err("invalid stack weapon"),
            _ => Err("stack weapon registration failed; see the preceding log entry"),
        }
    }
    /// # Safety
    /// The context and its strings must be valid throughout this callback.
    #[doc(hidden)]
    pub unsafe fn from_raw(pointer: *const RawContext) -> Option<Self> {
        let raw = pointer.as_ref()?;
        ((4..=ABI_VERSION).contains(&raw.abi_version)).then_some(Self {
            raw,
            extended: pointer.cast(),
            _thread: PhantomData,
        })
    }

    pub fn mod_id(&self) -> &str {
        unsafe { CStr::from_ptr(self.raw.mod_id) }
            .to_str()
            .unwrap_or("")
    }

    pub fn private_dir(&self) -> &Path {
        Path::new(
            unsafe { CStr::from_ptr(self.raw.private_dir) }
                .to_str()
                .unwrap_or(""),
        )
    }

    pub fn log(&self, level: Level, message: &str) -> bool {
        unsafe {
            (self.raw.log)(
                self.raw.logs_dir,
                level as c_int,
                message.as_ptr(),
                message.len(),
            ) == 0
        }
    }

    /// Queue a recipe using Terraria item IDs during initialization.
    pub fn add_recipe(&self, recipe: Recipe<'_>) -> Result<(), &'static str> {
        match unsafe {
            (self.raw.add_recipe)(
                self.raw.mod_id,
                recipe.result,
                recipe.count,
                recipe.ingredients.as_ptr(),
                recipe.ingredients.len(),
                recipe.station.unwrap_or(-1),
            )
        } {
            0 => Ok(()),
            -2 => Err("invalid recipe"),
            _ => Err("recipe registration unavailable"),
        }
    }
}

pub type InitResult = Result<(), Box<dyn std::error::Error>>;

/// Export initialization and cleanup entry points for a native mod.
#[macro_export]
macro_rules! export_mod {
    ($init:path, $cleanup:path) => {
        #[no_mangle]
        unsafe extern "C" fn rust_mod_init(raw: *const $crate::RawContext) -> std::ffi::c_int {
            let Some(context) = (unsafe { $crate::Context::from_raw(raw) }) else {
                return -1;
            };
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| $init(&context))) {
                Ok(Ok(())) => 0,
                Ok(Err(error)) => {
                    context.log($crate::Level::Error, &error.to_string());
                    -1
                }
                Err(_) => {
                    context.log($crate::Level::Error, "initialization panicked");
                    -1
                }
            }
        }

        #[no_mangle]
        unsafe extern "C" fn rust_mod_cleanup(raw: *const $crate::RawContext) {
            if let Some(context) = unsafe { $crate::Context::from_raw(raw) } {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| $cleanup(&context)))
                    .is_err()
                {
                    context.log($crate::Level::Error, "cleanup panicked");
                }
            }
        }
    };
}
