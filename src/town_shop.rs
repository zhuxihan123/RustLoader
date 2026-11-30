use super::*;
use rustloader_sdk::ShopOffer;

struct Game {
    local_player: usize,
    talk_npc: usize,
    npcs: usize,
    stock: usize,
    price: usize,
    defaults: usize,
    shop_item: usize,
    item_type: usize,
    selected_item: usize,
    expected_price: ExpectedPrice,
}

#[no_mangle]
static mut patchlib_install_typed_hook: Option<
    unsafe extern "C" fn(Handle, Handle, *mut Handle) -> bool,
> = None;
#[no_mangle]
static mut patchlib_uninstall_typed_hook: Option<unsafe extern "C" fn(Handle) -> bool> = None;
static SELLBACK_HOOK: Mutex<Option<(usize, ExpectedPrice)>> = Mutex::new(None);

type ExpectedPrice = unsafe extern "C" fn(Handle, Handle, *mut i64, *mut i64, Handle);
static GAME: OnceLock<Game> = OnceLock::new();

thread_local! {
    static RECEIPTS: std::cell::RefCell<HashMap<ReceiptKey, i64>> = std::cell::RefCell::new(HashMap::new());
    static SHOP_LABEL: Cell<(*mut c_int, c_int)> = const { Cell::new((ptr::null_mut(), 0)) };
    static OPENING_SHOP: std::cell::RefCell<Option<OpeningShop>> = const { std::cell::RefCell::new(None) };
    static PURCHASE: std::cell::RefCell<Option<Purchase>> = const { std::cell::RefCell::new(None) };
}

pub(crate) unsafe extern "C" fn enable(
    owner: *const c_char,
    offers: *const ShopOffer,
    count: usize,
) -> c_int {
    if owner.is_null() || offers.is_null() || !(1..=40).contains(&count) {
        return INVALID;
    }
    let offers = std::slice::from_raw_parts(offers, count);
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(CStr::from_ptr(owner).to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.town)
    else {
        return INVALID;
    };
    let item_count = match install() {
        Ok(count) => count,
        Err(message) => {
            entry.data.log(2, message);
            return ERROR;
        }
    };
    if offers.iter().any(|offer| {
        offer.item <= 0 || offer.item >= item_count || !(1..=100_000_000).contains(&offer.copper)
    }) {
        entry.data.log(
            2,
            "Shop offer requires a vanilla item ID and a positive copper price",
        );
        return INVALID;
    }
    *entry.data.shop.lock().unwrap() = offers.to_vec();
    if SELLBACK_HOOK.lock().unwrap().is_none() {
        entry
            .data
            .log(2, "Native same-shop sellback price hook unavailable");
    }
    OK
}

unsafe fn install() -> Result<c_int, &'static str> {
    let ty = weapon::patchlib_type_get_type.ok_or("missing shop type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing shop field lookup")?;
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing shop method lookup")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing shop hooks")?;
    weapon::patchlib_method_invoke_args.ok_or("missing shop invoke API")?;
    patchlib_array_length.ok_or("missing shop array length API")?;
    patchlib_array_at.ok_or("missing shop array read API")?;
    let terraria = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, player, storage, item) = (
        terraria(c"Main"),
        terraria(c"Player"),
        terraria(c"InventoryStorage"),
        terraria(c"Item"),
    );
    let dialogue = ty(c"".as_ptr(), c"GUINPCDialogue".as_ptr());
    let shop = ty(c"".as_ptr(), c"GUIShop".as_ptr());

    if [main, player, storage, item, dialogue, shop].contains(&ptr::null_mut()) {
        return Err("missing PE native shop classes");
    }
    let expected = method(player, c"GetItemExpectedPrice".as_ptr(), 3);
    let expected_method = expected;
    let pointer = patchlib_method_get_pointer.ok_or("missing purchase price method pointer API")?;
    if expected.is_null() {
        return Err("missing native purchase price method");
    }
    let expected = pointer(expected);
    if expected.is_null() {
        return Err("missing native purchase price entry point");
    }
    let sellback = ty(
        c"Terraria.GameContent".as_ptr(),
        c"ItemShopSellbackHelper".as_ptr(),
    );
    if sellback.is_null() {
        return Err("missing PE sellback helper");
    }
    let game = Game {
        local_player: method(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        talk_npc: field(player, c"talkNPC".as_ptr()) as usize,
        npcs: field(main, c"npc".as_ptr()) as usize,
        stock: field(storage, c"item".as_ptr()) as usize,
        price: field(item, c"shopCustomPrice".as_ptr()) as usize,
        defaults: method(item, c"SetDefaults".as_ptr(), 2) as usize,
        shop_item: field(item, c"isAShopItem".as_ptr()) as usize,
        item_type: field(item, c"type".as_ptr()) as usize,
        selected_item: method(shop, c"get_SelectedItem".as_ptr(), 0) as usize,
        expected_price: std::mem::transmute::<Handle, ExpectedPrice>(expected),
    };
    if [
        game.local_player,
        game.talk_npc,
        game.npcs,
        game.stock,
        game.price,
        game.defaults,
        game.shop_item,
        game.item_type,
        game.selected_item,
    ]
    .contains(&0)
    {
        return Err("missing PE native shop methods or fields");
    }
    let _ = GAME.set(game);
    let hooks: [(Handle, Option<weapon::Prefix>, Option<weapon::Postfix>); 7] = [
        (
            method(dialogue, c"SetupButtonText".as_ptr(), 6),
            Some(show_shop),
            Some(restore_npc_type),
        ),
        (
            method(dialogue, c"Option1Clicked".as_ptr(), 1),
            Some(open_shop),
            Some(finish_opening_shop),
        ),
        (
            method(storage, c"SetupShop".as_ptr(), 1),
            None,
            Some(populate_shop),
        ),
        (
            method(shop, c"PurchasePressedAndHeld".as_ptr(), 1),
            Some(begin_purchase),
            Some(end_purchase),
        ),
        (
            method(shop, c"PurchasePendingItems".as_ptr(), 0),
            Some(begin_purchase),
            Some(end_purchase),
        ),
        (
            method(player, c"BuyItem".as_ptr(), 2),
            None,
            Some(log_purchase),
        ),
        (
            method(sellback, c"Clear".as_ptr(), 0),
            None,
            Some(clear_receipts),
        ),
    ];
    if hooks.iter().any(|(target, _, _)| target.is_null()) {
        return Err("missing PE shop button or inventory callback");
    }
    let mut ids = HOUSING_HOOKS.lock().unwrap();
    for (index, (target, pre, post)) in (14..21).zip(hooks) {
        if ids[index].is_none() {
            let id = install(target, pre, post);
            if id < 0 {
                return Err("could not install PE shop callback");
            }
            ids[index] = Some(id);
        }
    }
    install_sellback(expected_method);
    Ok(6196) // ItemID.Count in Terraria PE 1.4.6
}

unsafe fn talking_to(game: &Game) -> Option<Handle> {
    let player: Handle = call_static(game.local_player)?;
    if player.is_null() {
        return None;
    }
    let index = usize::try_from(read::<c_int>(game.talk_npc as Handle, player)?).ok()?;
    let npcs = read::<Handle>(game.npcs as Handle, ptr::null_mut())?;
    if npcs.is_null() || index >= patchlib_array_length?(npcs) {
        return None;
    }
    let mut npc: Handle = ptr::null_mut();
    (patchlib_array_at?(npcs, index, ptr::from_mut(&mut npc).cast()) && !npc.is_null())
        .then_some(npc)
}

extern "C" fn show_shop(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe {
        if let Some(npc) = GAME.get().and_then(|game| talking_to(game)) {
            let registry = entries().lock().unwrap();
            if let Some(entry) = registry
                .values()
                .find(|entry| town_entry(entry, npc) && !entry.data.shop.lock().unwrap().is_empty())
            {
                let kind = address::<c_int>(entry.data.npc_type, npc);
                if !kind.is_null() {
                    SHOP_LABEL.with(|state| {
                        if state.get().0.is_null() {
                            state.set((kind, kind.read_unaligned()));
                            // The mobile dialogue uses this vanilla branch to label its shop button.
                            kind.write_unaligned(17);
                        }
                    });
                }
            }
        }
    }
    false
}

extern "C" fn restore_npc_type(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    let (kind, previous) = SHOP_LABEL.with(|state| state.replace((ptr::null_mut(), 0)));
    if !kind.is_null() {
        unsafe { kind.write_unaligned(previous) };
    }
}

struct OpeningShop {
    kind: *mut c_int,
    original_type: c_int,
    offers: Vec<ShopOffer>,
    logs: CString,
    stocked: bool,
}

extern "C" fn open_shop(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe { prepare_opening_shop() };
    false
}

unsafe fn prepare_opening_shop() -> Option<()> {
    let npc = talking_to(GAME.get()?)?;
    let registry = entries().lock().unwrap();
    let entry = registry.values().find(|entry| town_entry(entry, npc))?;
    let offers = entry.data.shop.lock().unwrap().clone();
    if offers.is_empty() {
        return None;
    }
    let kind = address::<c_int>(entry.data.npc_type, npc);
    if kind.is_null() {
        return None;
    }
    OPENING_SHOP.with(|current| {
        let mut current = current.borrow_mut();
        if current.is_some() {
            return;
        }
        reset_receipts();
        *current = Some(OpeningShop {
            kind,
            original_type: kind.read_unaligned(),
            offers,
            logs: entry.data.logs.clone(),
            stocked: false,
        });
        // The PE merchant click runs the native inventory/shop page transition.
        kind.write_unaligned(17);
    });
    Some(())
}

extern "C" fn finish_opening_shop(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    if let Some(shop) = OPENING_SHOP.with(|current| current.take()) {
        let message: &[u8] = if shop.stocked {
            b"Town NPC shop stocked through the native mobile button"
        } else {
            b"Town NPC shop inventory callback did not populate stock"
        };
        unsafe {
            shop.kind.write_unaligned(shop.original_type);
            crate::write_log(
                shop.logs.as_ptr(),
                if shop.stocked { 0 } else { 2 },
                message.as_ptr(),
                message.len(),
            );
        }
    }
}

extern "C" fn populate_shop(storage: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    OPENING_SHOP.with(|current| {
        if let Some(shop) = current.borrow_mut().as_mut() {
            if !shop.stocked {
                shop.stocked = unsafe { write_stock(storage, &shop.offers) }.is_some();
            }
        }
    });
}
#[repr(C)]
struct OptionalPrice {
    present: bool,
    value: c_int,
}

unsafe fn write_stock(storage: Handle, offers: &[ShopOffer]) -> Option<()> {
    let game = GAME.get()?;
    if storage.is_null() {
        return None;
    }
    let array = read::<Handle>(game.stock as Handle, storage)?;
    if array.is_null() {
        return None;
    }
    for index in 0..patchlib_array_length?(array) {
        let mut item: Handle = ptr::null_mut();
        if !patchlib_array_at?(array, index, ptr::from_mut(&mut item).cast()) || item.is_null() {
            continue;
        }
        let offer = offers.get(index);
        let mut item_id = offer.map_or(0, |offer| offer.item);
        let mut variant: Handle = ptr::null_mut();
        let mut args = [
            ptr::from_mut(&mut item_id).cast(),
            ptr::from_mut(&mut variant).cast(),
        ];
        if !weapon::patchlib_method_invoke_args?(
            game.defaults as Handle,
            item,
            ptr::null_mut(),
            args.as_mut_ptr(),
        ) {
            continue;
        }
        set(
            game.price as Handle,
            item,
            OptionalPrice {
                present: offer.is_some(),
                value: offer.map_or(0, |offer| offer.copper),
            },
        );
        set(game.shop_item as Handle, item, offer.is_some());
    }
    Some(())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ReceiptKey {
    player: usize,
    seller: c_int,
    item: c_int,
}

struct Purchase {
    logs: CString,
    key: ReceiptKey,
    listed: i64,
}
extern "C" fn begin_purchase(shop: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    PURCHASE.with(|current| current.replace(unsafe { purchase_context(shop) }));
    false
}

unsafe fn purchase_context(shop: Handle) -> Option<Purchase> {
    let game = GAME.get()?;
    let npc = talking_to(game)?;
    let logs = {
        let registry = entries().lock().unwrap();
        let entry = registry
            .values()
            .find(|entry| town_entry(entry, npc) && !entry.data.shop.lock().unwrap().is_empty())?;
        entry.data.logs.clone()
    };
    if shop.is_null() {
        return None;
    }
    let player: Handle = call_static(game.local_player)?;
    let selected = call_object(game.selected_item, shop, ptr::null_mut())?;
    let item = read::<c_int>(game.item_type as Handle, selected)?;
    if item <= 0 || player.is_null() {
        return None;
    }
    let (mut selling, mut listed) = (0_i64, 0_i64);
    (game.expected_price)(player, selected, &mut selling, &mut listed, ptr::null_mut());
    let seller = read::<c_int>(game.talk_npc as Handle, player)?;
    Some(Purchase {
        logs,
        key: ReceiptKey {
            player: player as usize,
            seller,
            item,
        },
        listed,
    })
}

extern "C" fn end_purchase(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    PURCHASE.with(|current| current.take());
}

extern "C" fn log_purchase(_: Handle, args: *mut Handle, result: Handle, _: *const c_void) {
    if args.is_null() || result.is_null() {
        return;
    }
    PURCHASE.with(|current| {
        let current = current.borrow();
        let Some(purchase) = current.as_ref() else { return; };
        unsafe {
            let cost = args.read();
            if cost.is_null() { return; }
            let charged = cost.cast::<i64>().read_unaligned();
            let success = result.cast::<bool>().read_unaligned();
            if success && charged > 0 && charged == purchase.listed {
                RECEIPTS.with(|receipts| receipts.borrow_mut().insert(purchase.key, charged));
            }
            let message = format!(
                "Town NPC purchase: item {}, quoted unit price {} copper, requested total {} copper, success {}",
                purchase.key.item, purchase.listed, charged, success,
            );
            crate::write_log(purchase.logs.as_ptr(), 0, message.as_ptr(), message.len());
        }
    });
}

pub(super) fn reset_receipts() {
    RECEIPTS.with(|receipts| receipts.borrow_mut().clear());
}

extern "C" fn clear_receipts(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    reset_receipts();
}

unsafe fn install_sellback(method: Handle) {
    let mut hook = SELLBACK_HOOK.lock().unwrap();
    if hook.is_some() {
        return;
    }
    let (Some(install), Some(_)) = (patchlib_install_typed_hook, patchlib_uninstall_typed_hook)
    else {
        return;
    };
    let mut original = ptr::null_mut();
    if install(method, sellback_price as *const () as Handle, &mut original) && !original.is_null()
    {
        *hook = Some((
            method as usize,
            std::mem::transmute::<Handle, ExpectedPrice>(original),
        ));
    }
}

pub(super) fn uninstall_sellback() -> bool {
    let mut hook = SELLBACK_HOOK.lock().unwrap();
    if let Some((method, _)) = *hook {
        if !unsafe { patchlib_uninstall_typed_hook.unwrap()(method as Handle) } {
            return false;
        }
        *hook = None;
    }
    reset_receipts();
    true
}

unsafe extern "C" fn sellback_price(
    player: Handle,
    item: Handle,
    selling: *mut i64,
    buying: *mut i64,
    info: Handle,
) {
    let original = SELLBACK_HOOK
        .lock()
        .unwrap()
        .as_ref()
        .map(|(_, original)| *original);
    let Some(original) = original else {
        return;
    };
    original(player, item, selling, buying, info);
    if !buying.is_null() {
        if let Some(paid) = receipt_price(player, item) {
            // The vanilla tooltip and SellItem both apply this price only to
            // the quantity recorded by ItemShopSellbackHelper for this shop.
            buying.write_unaligned(paid);
        }
    }
}

unsafe fn receipt_price(player: Handle, item: Handle) -> Option<i64> {
    let game = GAME.get()?;
    if player.is_null()
        || item.is_null()
        || RECEIPTS.with(|receipts| receipts.borrow().is_empty())
        || read::<bool>(game.shop_item as Handle, item)?
    {
        return None;
    }
    let seller = read::<c_int>(game.talk_npc as Handle, player)?;
    let item = read::<c_int>(game.item_type as Handle, item)?;
    let key = ReceiptKey {
        player: player as usize,
        seller,
        item,
    };
    RECEIPTS.with(|receipts| receipts.borrow().get(&key).copied())
}
