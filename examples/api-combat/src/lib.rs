use rustloader_sdk::{
    export_mod, AccessoryLayer, ArmorTextureLayer, AttackClass, Context, EquipBonus, EquipFrame,
    EquipmentSlot, Feature, InitResult, ItemAttack, ItemEquipment, ItemIngredient, ItemOptions,
    ItemSpec, ProjectileBehavior, ProjectileFrame, ProjectileHit, ProjectileOptions,
    ProjectileTrigger,
};
use std::ffi::CStr;

fn init(context: &Context<'_>) -> InitResult {
    let bow = c"IndigoBow";
    let arrows = c"IndigoArrow";
    let spear = c"IndigoSpear";
    for (name, display, tooltip, color, stack, style, material, recipe_count) in [
        (
            bow,
            c"靛蓝弓",
            c"使用箭类弹药",
            [113, 125, 242],
            1,
            5,
            false,
            1,
        ),
        (
            arrows,
            c"靛蓝火箭",
            c"命中可以造成燃烧",
            [255, 123, 48],
            999,
            0,
            true,
            20,
        ),
        (
            spear,
            c"靛蓝长矛",
            c"使用原版长矛动作",
            [115, 220, 255],
            1,
            5,
            false,
            1,
        ),
    ] {
        register(
            context,
            name,
            display,
            tooltip,
            color,
            ItemOptions {
                max_stack: stack,
                use_style: style,
                material,
                consumable: name == arrows,
                ..Default::default()
            },
            recipe_count,
        )?;
    }
    context.set_item_attack(
        bow,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 10,
            projectile: 1,
            shoot_speed: 8.0,
            knockback: 2.0,
            use_ammo: 40,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.set_item_attack(
        arrows,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 5,
            projectile: 2,
            shoot_speed: 3.0,
            knockback: 1.0,
            ammo: 40,
            ..Default::default()
        },
    )?;
    context.set_item_attack(
        spear,
        ItemAttack {
            damage: 14,
            projectile: 49,
            shoot_speed: 3.5,
            knockback: 4.0,
            hide_item: true,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;

    let pieces = [c"IndigoHelm", c"IndigoCoat", c"IndigoLegs"];
    for (index, (name, display, slot)) in [
        (pieces[0], c"靛蓝头盔", EquipmentSlot::Head),
        (pieces[1], c"靛蓝胸甲", EquipmentSlot::Body),
        (pieces[2], c"靛蓝护腿", EquipmentSlot::Legs),
    ]
    .into_iter()
    .enumerate()
    {
        register(
            context,
            name,
            display,
            c"每件 2 防御，三件齐穿额外加 6 防御，夜晚再加 10 最大魔力",
            [89 + index as u8 * 20, 112, 221],
            ItemOptions::default(),
            1,
        )?;
        context.set_item_equipment(
            name,
            ItemEquipment {
                slot,
                appearance: 1,
                defense: 2,
                bonus: EquipBonus::default(),
            },
        )?;
    }
    context.set_armor_set(
        pieces[0],
        pieces[1],
        pieces[2],
        EquipBonus {
            defense: 6,
            ..Default::default()
        },
    )?;
    context.set_armor_texture(
        pieces[0],
        ArmorTextureLayer::Head,
        40,
        1120,
        &helmet_sheet(),
    )?;

    let charm = c"IndigoCharm";
    register(
        context,
        charm,
        c"靛蓝徽章",
        c"装备后增加 3 防御和 20 最大魔力，受伤时加快回复",
        [180, 131, 242],
        ItemOptions::default(),
        1,
    )?;
    context.set_item_equipment(
        charm,
        ItemEquipment {
            slot: EquipmentSlot::Accessory,
            appearance: 0,
            defense: 3,
            bonus: EquipBonus {
                max_mana: 20,
                ..Default::default()
            },
        },
    )?;
    context.set_equip_effect(charm, wounded_regen)?;
    context.set_armor_set_effect(pieces[0], pieces[1], pieces[2], night_set_bonus)?;
    if let Err(error) =
        context.set_accessory_texture(charm, AccessoryLayer::Neck, 40, 1120, &charm_sheet())
    {
        context.log(rustloader_sdk::Level::Warn, &error.to_string());
    }
    add_custom_attacks(context)?;
    Ok(())
}

fn register(
    context: &Context<'_>,
    name: &CStr,
    display: &CStr,
    tooltip: &CStr,
    color: [u8; 3],
    options: ItemOptions,
    recipe_count: i32,
) -> InitResult {
    let mut rgba = [0; 16 * 16 * 4];
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % 16) as i32, (i / 16) as i32);
        if (x - 8).abs() + (y - 8).abs() <= 7 {
            pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    context.register_item(ItemSpec {
        name,
        display,
        tooltip: Some(tooltip),
        width: 16,
        height: 16,
        rgba: &rgba,
        options,
        on_use: None,
    })?;
    context.add_item_recipe(
        name,
        recipe_count,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;
    Ok(())
}

fn helmet_sheet() -> Vec<u8> {
    let mut rgba = vec![0; 40 * 1120 * 4];
    for frame in 0..20 {
        for y in 5..23 {
            for x in 10..30 {
                let pixel = ((frame * 56 + y) * 40 + x) * 4;
                let color = if y < 12 {
                    [104, 140, 250, 255]
                } else {
                    [53, 61, 138, 255]
                };
                rgba[pixel..pixel + 4].copy_from_slice(&color);
            }
        }
    }
    rgba
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);

fn add_custom_attacks(context: &Context<'_>) -> InitResult {
    let bolt = c"IndigoPlasmaBolt";
    let gun = c"IndigoRepeater";
    let ammo = c"IndigoCell";
    let group = c"IndigoPlasma";
    let tint = [143, 105, 255];
    context.register_projectile(
        bolt,
        12,
        12,
        &projectile_pixels([120, 161, 255]),
        ProjectileOptions {
            penetrate: 2,
            on_tick: Some(bolt_motion),
            on_hit: Some(bolt_hit),
            ..Default::default()
        },
    )?;
    register(
        context,
        gun,
        c"靛蓝连发器",
        c"只使用靛蓝能量弹",
        tint,
        ItemOptions {
            use_style: 5,
            auto_reuse: true,
            use_ticks: 12,
            ..Default::default()
        },
        1,
    )?;
    register(
        context,
        ammo,
        c"靛蓝能量弹",
        c"靛蓝连发器专用弹药",
        tint,
        ItemOptions {
            max_stack: 999,
            consumable: true,
            ..Default::default()
        },
        30,
    )?;
    context.set_item_attack(
        gun,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 12,
            shoot_speed: 10.0,
            knockback: 1.0,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.set_item_attack(
        ammo,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 4,
            ..Default::default()
        },
    )?;
    context.set_ammo_group(gun, group, false)?;
    context.set_ammo_group(ammo, group, true)?;
    context.bind_item_projectile(gun, bolt, ProjectileTrigger::NormalUse)?;
    context.bind_item_projectile(ammo, bolt, ProjectileTrigger::NormalUse)?;

    let cases = [
        (
            c"IndigoChain",
            c"靛蓝链球",
            c"长按旋转，松手抛出，飞到尽头后收回",
            ProjectileBehavior::Flail,
            AttackClass::Melee,
            false,
        ),
        (
            c"IndigoDisc",
            c"靛蓝回旋镖",
            c"飞到指定距离后回收",
            ProjectileBehavior::Boomerang,
            AttackClass::Melee,
            false,
        ),
        (
            c"IndigoSummon",
            c"靛蓝召唤杖",
            c"召唤一只自动索敌的仆从",
            ProjectileBehavior::Minion,
            AttackClass::Summon,
            false,
        ),
        (
            c"IndigoBeam",
            c"靛蓝光束杖",
            c"持续按住发出光束并耗蓝",
            ProjectileBehavior::Beam,
            AttackClass::Magic,
            false,
        ),
        (
            c"IndigoCharge",
            c"靛蓝蓄力杖",
            c"按住蓄力，松手发射",
            ProjectileBehavior::Custom,
            AttackClass::Magic,
            true,
        ),
    ];
    for (name, display, tooltip, behavior, class, release) in cases {
        register(
            context,
            name,
            display,
            tooltip,
            tint,
            ItemOptions {
                use_style: 5,
                use_ticks: 20,
                ..Default::default()
            },
            1,
        )?;
        context.set_item_attack(
            name,
            ItemAttack {
                class,
                damage: 14,
                knockback: 2.0,
                shoot_speed: 12.0,
                channel: behavior == ProjectileBehavior::Beam
                    || behavior == ProjectileBehavior::Flail
                    || release,
                no_contact_damage: true,
                hide_item: matches!(
                    behavior,
                    ProjectileBehavior::Flail | ProjectileBehavior::Boomerang
                ),
                mana: if matches!(class, AttackClass::Magic | AttackClass::Summon) {
                    4
                } else {
                    0
                },
                ..Default::default()
            },
        )?;
        {
            context.register_projectile(
                name,
                12,
                12,
                &projectile_pixels(tint),
                ProjectileOptions {
                    behavior,
                    penetrate: -1,
                    range: if behavior == ProjectileBehavior::Beam {
                        550.0
                    } else {
                        320.0
                    },
                    ..Default::default()
                },
            )?;
        }
        context.bind_item_projectile(
            name,
            name,
            if release {
                ProjectileTrigger::Release
            } else {
                ProjectileTrigger::NormalUse
            },
        )?;
        // 三发扇形是 ABI 25 才有的能力：老加载器上降级成单发，不要因此拒绝加载（清单仍声明 24）。
        if behavior == ProjectileBehavior::Boomerang && context.supports(Feature::ProjectileBurst) {
            // 一次三发、扇形 24 度、飞行/回收速度 16。
            context.set_projectile_burst(name, 3, 16.0, 24.0)?;
        }
    }
    Ok(())
}

fn projectile_pixels(tint: [u8; 3]) -> [u8; 12 * 12 * 4] {
    let mut pixels = [0; 12 * 12 * 4];
    for y in 1_usize..11 {
        for x in 1_usize..11 {
            if x.abs_diff(6) + y.abs_diff(6) > 5 {
                continue;
            }
            let offset = (y * 12 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&[tint[0], tint[1], tint[2], 255]);
        }
    }
    pixels
}

extern "C" fn bolt_motion(frame: &mut ProjectileFrame) {
    frame.velocity_y = (frame.velocity_y + 0.055).min(12.0);
}

extern "C" fn bolt_hit(hit: &mut ProjectileHit) {
    hit.buff_id = 24;
    hit.buff_ticks = 180;
}

extern "C" fn wounded_regen(frame: &mut EquipFrame) {
    if frame.life < frame.max_life {
        frame.bonus.life_regen = 4;
    }
}

extern "C" fn night_set_bonus(frame: &mut EquipFrame) {
    if frame.is_night {
        frame.bonus.max_mana = 10;
    }
}

fn charm_sheet() -> Vec<u8> {
    let mut rgba = vec![0; 40 * 1120 * 4];
    for frame in 0..20 {
        for y in 20_usize..27 {
            for x in 16_usize..24 {
                if x.abs_diff(20) + y.abs_diff(23) > 4 {
                    continue;
                }
                let pixel = ((frame * 56 + y) * 40 + x) * 4;
                rgba[pixel..pixel + 4].copy_from_slice(&[198, 131, 255, 255]);
            }
        }
    }
    rgba
}
