//! Structured errors and capability negotiation.
//!
//! Every fallible SDK call returns [`ModResult`], so a caller (human or AI)
//! can branch on *why* something failed instead of matching English text:
//!
//! ```
//! use rustloader_sdk::{Feature, ModError};
//!
//! fn register(ctx: &rustloader_sdk::Context<'_>) {
//!     match ctx.require(Feature::BossLaser) {
//!         Ok(()) => { /* supported */ }
//!         Err(ModError::Unsupported { required_abi, current_abi, .. }) => {
//!             // Degrade gracefully: the kernel is older than required_abi.
//!             let _ = (required_abi, current_abi);
//!         }
//!         Err(other) => { let _ = other; }
//!     }
//! }
//! ```
//!
//! The three rules extension code must follow:
//!
//! 1. ABI gating goes through [`Feature`] + [`Context::require`]. Never compare
//!    `abi_version` against a literal in a public method.
//! 2. A kernel rejection becomes [`ModError::Rejected`] and keeps the raw
//!    `code`, so logs and callers can correlate.
//! 3. A programming mistake (bad argument, missing prerequisite) becomes
//!    [`ModError::Invalid`] with the offending field named.

use std::fmt;

/// A capability that depends on a minimum RustLoader SDK ABI version.
///
/// The numbering mirrors the historical `RawContextV5`..`RawContextV24`
/// chain: feature `X` is available from `required_abi()` onward. Keep the
/// table below in sync with `sdk/src/lib.rs` when a new versioned context is
/// appended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Feature {
    /// Custom town NPC dialogue lines.
    TownDialogue,
    /// Conditional town NPC arrival.
    TownArrival,
    /// Custom town NPC shop offers.
    TownShop,
    /// Town NPC biome/neighbour preferences.
    TownPreferences,
    /// Custom NPC attack configuration.
    NpcAttack,
    /// Boss dash configuration.
    BossDash,
    /// Per-frame NPC action callback.
    NpcAction,
    /// Segmented NPC body chain.
    NpcChain,
    /// Boss laser configuration.
    BossLaser,
    /// Beam pattern configuration.
    BeamPattern,
    /// Independently hurtable Boss parts.
    BossParts,
    /// Boss health bar mode.
    BossHealthBar,
    /// Custom sound cue registration.
    Sound,
    /// Playing a registered custom sound.
    PlaySound,
    /// World event music through a custom sound cue.
    EventMusic,
    /// Custom tool registration.
    Tool,
    /// World event registration.
    Event,
    /// World event rules and conditions.
    EventRules,
    /// World event end conditions.
    EventEnd,
    /// World event visuals.
    EventVisuals,
    /// World event HUD icon.
    EventIcon,
    /// Generic item registration.
    Item,
    /// Named-item recipes.
    ItemRecipe,
    /// Item attack configuration.
    ItemAttack,
    /// Item equipment configuration.
    ItemEquipment,
    /// Armor set configuration.
    ArmorSet,
    /// Armor texture layers.
    ArmorTexture,
    /// Accessory texture layers.
    AccessoryTexture,
    /// Custom projectile registration.
    Projectile,
    /// Binding an item to a projectile.
    ItemProjectile,
    /// Custom ammo groups.
    AmmoGroup,
    /// Equipment per-frame callback.
    EquipEffect,
    /// Armor set equipment callback.
    ArmorSetEffect,
    /// Several projectiles per shot and a boomerang flight speed.
    ProjectileBurst,
}

impl Feature {
    /// Every known feature, oldest ABI first.
    pub const ALL: &'static [Feature] = &[
        Feature::TownDialogue,
        Feature::TownArrival,
        Feature::TownShop,
        Feature::TownPreferences,
        Feature::NpcAttack,
        Feature::BossDash,
        Feature::NpcAction,
        Feature::NpcChain,
        Feature::BossLaser,
        Feature::BeamPattern,
        Feature::BossParts,
        Feature::BossHealthBar,
        Feature::Sound,
        Feature::PlaySound,
        Feature::EventMusic,
        Feature::Tool,
        Feature::Event,
        Feature::EventRules,
        Feature::EventEnd,
        Feature::EventVisuals,
        Feature::EventIcon,
        Feature::Item,
        Feature::ItemRecipe,
        Feature::ItemAttack,
        Feature::ItemEquipment,
        Feature::ArmorSet,
        Feature::ArmorTexture,
        Feature::AccessoryTexture,
        Feature::Projectile,
        Feature::ItemProjectile,
        Feature::AmmoGroup,
        Feature::EquipEffect,
        Feature::ArmorSetEffect,
        Feature::ProjectileBurst,
    ];

    /// Human-readable name, stable across versions (used in logs and errors).
    pub const fn name(self) -> &'static str {
        match self {
            Feature::TownDialogue => "town dialogue",
            Feature::TownArrival => "town arrival",
            Feature::TownShop => "town shop",
            Feature::TownPreferences => "town preferences",
            Feature::NpcAttack => "NPC attack",
            Feature::BossDash => "Boss dash",
            Feature::NpcAction => "NPC action",
            Feature::NpcChain => "segmented NPC",
            Feature::BossLaser => "Boss laser",
            Feature::BeamPattern => "beam pattern",
            Feature::BossParts => "Boss parts",
            Feature::BossHealthBar => "Boss health bar",
            Feature::Sound => "custom sound",
            Feature::PlaySound => "custom sound playback",
            Feature::EventMusic => "custom event music",
            Feature::Tool => "custom tool",
            Feature::Event => "world event",
            Feature::EventRules => "event rules",
            Feature::EventEnd => "event ending",
            Feature::EventVisuals => "event visuals",
            Feature::EventIcon => "event icon",
            Feature::Item => "generic item",
            Feature::ItemRecipe => "named item recipe",
            Feature::ItemAttack => "item attack",
            Feature::ItemEquipment => "item equipment",
            Feature::ArmorSet => "armor set",
            Feature::ArmorTexture => "armor texture",
            Feature::AccessoryTexture => "accessory texture",
            Feature::Projectile => "custom projectile",
            Feature::ItemProjectile => "projectile binding",
            Feature::AmmoGroup => "ammo group",
            Feature::EquipEffect => "equipment callback",
            Feature::ArmorSetEffect => "armor set callback",
            Feature::ProjectileBurst => "projectile burst",
        }
    }

    /// Minimum SDK ABI version that provides this feature.
    pub const fn required_abi(self) -> i32 {
        match self {
            Feature::TownDialogue => 5,
            Feature::TownArrival => 6,
            Feature::TownShop => 7,
            Feature::TownPreferences => 8,
            Feature::NpcAttack => 9,
            Feature::BossDash => 10,
            Feature::NpcAction => 11,
            Feature::NpcChain | Feature::BossLaser => 12,
            Feature::BeamPattern | Feature::BossParts => 13,
            Feature::BossHealthBar => 14,
            Feature::Sound | Feature::PlaySound => 15,
            Feature::Tool => 16,
            Feature::Event => 17,
            Feature::EventRules | Feature::EventMusic => 18,
            Feature::EventEnd => 19,
            Feature::EventVisuals => 20,
            Feature::EventIcon => 21,
            Feature::Item | Feature::ItemRecipe => 22,
            Feature::ItemAttack
            | Feature::ItemEquipment
            | Feature::ArmorSet
            | Feature::ArmorTexture
            | Feature::AccessoryTexture => 23,
            Feature::Projectile
            | Feature::ItemProjectile
            | Feature::AmmoGroup
            | Feature::EquipEffect
            | Feature::ArmorSetEffect => 24,
            Feature::ProjectileBurst => 25,
        }
    }
}

impl fmt::Display for Feature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Errors returned by SDK operations.
///
/// `ModError` implements [`std::error::Error`], so a mod's `init` can keep
/// returning `InitResult`: `?` on a [`ModResult`] converts automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModError {
    /// The installed kernel/loader ABI is too old for `feature`.
    Unsupported {
        /// The capability that was requested.
        feature: Feature,
        /// ABI version needed for the capability.
        required_abi: i32,
        /// ABI version the host actually provided.
        current_abi: i32,
    },
    /// The host rejected a request that was otherwise well-formed.
    ///
    /// `code` is the raw negative value returned by the loader; `0` is never
    /// a rejection. Read the preceding `rustloader.log` line for details.
    Rejected {
        /// Stable operation name, e.g. `"register_item"`.
        operation: &'static str,
        /// Raw code from the loader.
        code: i32,
    },
    /// A caller-supplied value is unusable (wrong shape, empty, out of range).
    Invalid {
        /// Field or argument at fault.
        field: &'static str,
        /// Why it was rejected.
        detail: &'static str,
    },
    /// SDK-side precondition was not met (e.g. nothing registered yet).
    Internal(&'static str),
}

impl ModError {
    /// Build the "capability missing" error for a feature against `current_abi`.
    pub const fn unsupported(feature: Feature, current_abi: i32) -> Self {
        ModError::Unsupported {
            feature,
            required_abi: feature.required_abi(),
            current_abi,
        }
    }

    /// Build a rejection error.
    pub const fn rejected(operation: &'static str, code: i32) -> Self {
        ModError::Rejected { operation, code }
    }

    /// Build an argument error.
    pub const fn invalid(field: &'static str, detail: &'static str) -> Self {
        ModError::Invalid { field, detail }
    }

    /// True when the host is simply too old for the requested feature.
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, ModError::Unsupported { .. })
    }

    /// Raw loader code for [`ModError::Rejected`], if any.
    pub const fn code(&self) -> Option<i32> {
        match self {
            ModError::Rejected { code, .. } => Some(*code),
            _ => None,
        }
    }
}

impl fmt::Display for ModError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModError::Unsupported {
                feature,
                required_abi,
                current_abi,
            } => write!(
                f,
                "{feature} requires RustLoader SDK ABI {required_abi}, but the host provides ABI {current_abi}"
            ),
            ModError::Rejected { operation, code } => write!(
                f,
                "kernel rejected {operation} (code {code}); see the preceding rustloader.log entry"
            ),
            ModError::Invalid { field, detail } => write!(f, "invalid {field}: {detail}"),
            ModError::Internal(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ModError {}

/// Result alias used by every fallible SDK method.
pub type ModResult<T> = Result<T, ModError>;

/// The capability set of the host this mod is running on.
///
/// Obtained from [`Context::capabilities`](crate::Context::capabilities).
/// Cheap to copy; store it once during `init` if you branch on features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    abi: i32,
}

impl Capabilities {
    /// Wrap a host ABI version.
    pub const fn new(abi: i32) -> Self {
        Capabilities { abi }
    }

    /// ABI version reported by the host.
    pub const fn abi(self) -> i32 {
        self.abi
    }

    /// Whether `feature` is usable on this host.
    pub const fn contains(self, feature: Feature) -> bool {
        self.abi >= feature.required_abi()
    }

    /// Every feature usable on this host.
    pub fn supported(self) -> impl Iterator<Item = Feature> {
        Feature::ALL
            .iter()
            .copied()
            .filter(move |f| self.contains(*f))
    }

    /// Every feature missing on this host, with the ABI each one needs.
    pub fn missing(self) -> impl Iterator<Item = (Feature, i32)> {
        Feature::ALL
            .iter()
            .copied()
            .filter(move |f| !self.contains(*f))
            .map(move |f| (f, f.required_abi()))
    }
}

impl fmt::Display for Capabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ABI {} ({} features)",
            self.abi,
            self.supported().count()
        )
    }
}
