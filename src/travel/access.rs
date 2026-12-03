//! ITravelAccessable as TileTravelAnchor keeps it (the telepad is one too): the owner, the access mode (public,
//! private, protected), the five-item access code, the users who gave it, the label, the item shown and the
//! visibility; the anchor's and telepad's screens' buttons (ContainerTravelAccessable, ContainerTravelAuth), the label
//! payload, and who may open, use and harvest the block.
//!
//! Kept in the block entity's NBT (all of it reaches the client in the update tag, as Java's @Store did):
//! `accessMode`, `password` (five stacks), `itemLabel`, `label`, `authorisedUsers`, `invisible`, `owner`,
//! `ownerName`.

use super::*;
use crate::util::*;

pub(crate) const PUBLIC: i32 = 0;
pub(crate) const PRIVATE: i32 = 1;
pub(crate) const PROTECTED: i32 = 2;

pub(crate) fn uuid_str(u: u128) -> String {
    format!("{u:032x}")
}

pub(crate) fn owner(n: &Compound) -> Option<u128> {
    gs(n, "owner").and_then(|s| u128::from_str_radix(&s, 16).ok())
}

pub(crate) fn owner_name(n: &Compound) -> String {
    gs(n, "ownerName").unwrap_or_default()
}

pub(crate) fn mode(n: &Compound) -> i32 {
    gi(n, "accessMode", PUBLIC).clamp(0, 2)
}

pub(crate) fn visible(n: &Compound) -> bool {
    !gb(n, "invisible")
}

pub(crate) fn label(n: &Compound) -> String {
    gs(n, "label").unwrap_or_default()
}

fn authorised(n: &Compound, player: u128) -> bool {
    let me = uuid_str(player);
    glist(n, "authorisedUsers").iter().any(|t| matches!(t, Tag::String(s) if key_str(s) == me))
}

/// isOwnerUser. A block with no owner (placed by a command) is anyone's until someone opens it (Java's NOBODY owner
/// let no one in).
pub(crate) fn is_owner(n: &Compound, player: u128) -> bool {
    owner(n).is_none_or(|o| o == player)
}

/// canUiBeAccessed: the owner's alone.
pub(crate) fn can_ui(n: &Compound, player: u128) -> bool {
    is_owner(n, player)
}

/// canBlockBeAccessed: anyone's when public, else the owner's and the users who gave the code (FTB teams are not in
/// this pack).
pub(crate) fn can_access(n: &Compound, player: u128) -> bool {
    mode(n) == PUBLIC || is_owner(n, player) || authorised(n, player)
}

/// canSeeBlock: a private block is the owner's to see.
pub(crate) fn can_see(n: &Compound, player: u128) -> bool {
    mode(n) != PRIVATE || is_owner(n, player)
}

/// getRequiresPassword.
pub(crate) fn requires_password(n: &Compound, player: u128) -> bool {
    mode(n) == PROTECTED && !can_ui(n, player) && !authorised(n, player)
}

pub(crate) fn password(host: &dyn Host, n: &Compound) -> [Option<ItemStack>; 5] {
    let list = glist(n, "password");
    std::array::from_fn(|i| match list.get(i) {
        Some(Tag::Compound(c)) if !c.is_empty() => stack_from_nbt(host, c),
        _ => None,
    })
}

pub(crate) fn item_label(host: &dyn Host, n: &Compound) -> Option<ItemStack> {
    gc(n, "itemLabel").filter(|c| !c.is_empty()).and_then(|c| stack_from_nbt(host, c))
}

/// checkPassword: each slot as the code's (ItemStack.areItemStacksEqual, counts being one).
fn password_matches(code: &[Option<ItemStack>; 5], given: &[Option<ItemStack>; 5]) -> bool {
    code.iter().zip(given.iter()).all(|(c, g)| match (c, g) {
        (None, None) => true,
        (Some(c), Some(g)) => same(c, g),
        _ => false,
    })
}

fn stacks_nbt(host: &dyn Host, s: &[Option<ItemStack>; 5]) -> Tag {
    Tag::List(s.iter().map(|x| Tag::Compound(x.as_ref().map(|x| stack_to_nbt(host, x)).unwrap_or_default())).collect::<Vec<_>>().into())
}

/// A ghost slot's copy of the carried stack: one item (GhostSlot.setStackSizeLimit(1)), none for an empty hand.
fn ghost(carried: &Option<ItemStack>) -> Option<ItemStack> {
    carried.as_ref().and_then(|c| with_count(c, 1))
}

// ---- Placing (setOwner)

pub(crate) fn placed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, placer: Option<EntityRef>) {
    let Some(p) = placer.and_then(|e| host.players().server_players().into_iter().find(|p| p.entity() == e)) else { return };
    let mut c = Compound::new();
    ss(&mut c, "owner", &uuid_str(p.uuid()));
    ss(&mut c, "ownerName", p.name(&*host).unwrap_or_default());
    let _ = write(host, level, pos, c);
}

// ---- Opening

pub(crate) fn open(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: Pos, mode: Mode) -> bool {
    let Some(entity) = host.block_entity(level, pos) else { return false };
    if entity.data_slots(&*host).is_none_or(|d| d.len() < screens::DATA_SLOTS) {
        let _ = entity.set_data_slots(host, vec![0; screens::DATA_SLOTS]);
    } else {
        // The auth screen's "failed" mark starts clear.
        let _ = entity.set_data_slot(host, screens::D_FAILED as u32, 0);
    }
    let dim = dim_of(level);
    let uuid = player.uuid();
    st(|s| s.pending.insert(uuid, (dim, pos, mode)));
    let ok = matches!(player.open_menu(host, entity), Ok(true));
    st(|s| {
        if let Some(p) = s.pending.remove(&uuid)
            && ok
        {
            s.open.insert(uuid, p);
            if mode == Mode::Auth {
                s.codes.insert(uuid, Default::default());
            }
        }
    });
    ok
}

/// BlockTravelAnchor.openGui: the owner's settings; anyone else is told whose they are.
pub(crate) fn anchor_click(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: Pos) -> Option<InteractionResult> {
    let (_, n) = data_of(&*host, level, pos)?;
    if can_ui(&n, player.uuid()) {
        if owner(&n).is_none() {
            placed(host, level, pos, Some(player.entity()));
        }
        open(host, player, level, pos, Mode::Settings);
    } else if !sneaking(&*host, player) {
        action_bar(host, player, "enderio.chat.travel_accessable.error.private", vec![Text::literal(owner_name(&n))]);
    }
    Some(InteractionResult::SuccessServer)
}

/// PacketOpenAuthGui: the code screen of the protected block at `pos`, wherever it is.
pub(crate) fn open_auth(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: Pos) {
    open(host, player, level, pos, Mode::Auth);
}

// ---- Breaking (BlockTravelAnchor.removedByPlayer)

/// Whether `player` may break the travel block whose data is `n` (the owner, or anyone when it's public, or a creative
/// player's break that drops nothing); otherwise they are told whose it is.
pub(crate) fn may_harvest(host: &mut dyn ServerHost, player: u128, n: &Compound, will_harvest: bool) -> bool {
    let Some(p) = host.player(player) else { return true };
    let creative = p.is_creative(&*host).unwrap_or(false);
    if is_owner(n, player) || mode(n) == PUBLIC || (creative && !will_harvest) {
        return true;
    }
    action_bar(host, p, "enderio.chat.travel_accessable.error.harvest", vec![Text::literal(owner_name(n))]);
    false
}

// ---- The screens' buttons

pub(crate) const B_MODE: i32 = 10; // + PUBLIC / PRIVATE / PROTECTED
pub(crate) const B_VISIBLE: i32 = 20; // + 0 / 1
pub(crate) const B_PASSWORD: i32 = 30; // + 0..5
pub(crate) const B_ITEM_LABEL: i32 = 40;
pub(crate) const B_BACK: i32 = 50;
pub(crate) const B_CODE: i32 = 60; // + 0..5
pub(crate) const B_AUTHORISE: i32 = 70;

/// A settings or code button on the block entity's copy `e` (the anchor's or the telepad master's).
pub(crate) fn button(host: &mut dyn ServerHost, player: u128, pos: Pos, mode_open: Mode, e: &mut Fields, id: i32, carried: &mut Option<ItemStack>) {
    let n = &mut e.nbt;
    match mode_open {
        Mode::Settings => {
            if !can_ui(n, player) {
                return;
            }
            match id {
                // ITravelAccessableRemoteExec: EXEC_ACCESS_MODE, EXEC_VISIBLE.
                x if (B_MODE..B_MODE + 3).contains(&x) => si(n, "accessMode", x - B_MODE),
                x if (B_VISIBLE..B_VISIBLE + 2).contains(&x) => sb(n, "invisible", x == B_VISIBLE),
                // CtaGhostSlot.putStack: the code only while the block is protected.
                x if (B_PASSWORD..B_PASSWORD + 5).contains(&x) => {
                    if mode(n) != PROTECTED {
                        return;
                    }
                    let mut code = password(&*host, n);
                    code[(x - B_PASSWORD) as usize] = ghost(carried);
                    n.insert(js("password"), stacks_nbt(&*host, &code));
                }
                B_ITEM_LABEL => match ghost(carried) {
                    Some(s) => sc(n, "itemLabel", stack_to_nbt(&*host, &s)),
                    None => rm(n, "itemLabel"),
                },
                _ => return,
            }
            if let Some(dim) = st(|s| s.open.get(&player).map(|o| o.0.clone())) {
                queue_sync(&dim, pos);
            }
        }
        Mode::Auth => match id {
            x if (B_CODE..B_CODE + 5).contains(&x) => {
                let g = ghost(carried);
                st(|s| s.codes.entry(player).or_default()[(x - B_CODE) as usize] = g);
                if let Some(d) = e.data.get_mut(screens::D_FAILED) {
                    *d = 0;
                }
            }
            B_AUTHORISE => {
                let given = st(|s| s.codes.get(&player).cloned()).unwrap_or_default();
                let code = password(&*host, n);
                if password_matches(&code, &given) {
                    // authoriseUser: the player is let in from now on; the screen closes (GuiTravelAuth).
                    let mut users: Vec<Tag> = glist(n, "authorisedUsers").to_vec();
                    users.push(Tag::String(js(&uuid_str(player))));
                    n.insert(js("authorisedUsers"), Tag::List(users.into()));
                    st(|s| s.close.push(player));
                } else if let Some(d) = e.data.get_mut(screens::D_FAILED) {
                    *d = 1;
                }
            }
            _ => {}
        },
        _ => {}
    }
}

/// EXEC_LABEL: the label typed into the settings screen, from the owner with that screen open.
pub(crate) fn label_from_client(host: &mut dyn ServerHost, player: PlayerRef, r: &mut Rd<'_>) {
    let (Some(pos), Some(text)) = (r.pos(), r.str()) else { return };
    let Some((dim, open, mode)) = st(|s| s.open.get(&player.uuid()).cloned()) else { return };
    if open != pos || mode != Mode::Settings {
        return;
    }
    let Some(level) = host.level(&dim) else { return };
    let Some((_, n)) = data_of(&*host, level, pos) else { return };
    if !can_ui(&n, player.uuid()) {
        return;
    }
    let mut c = Compound::new();
    ss(&mut c, "label", &target::clean_label(&text));
    let _ = write(host, level, pos, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_rules() {
        let mut n = Compound::new();
        ss(&mut n, "owner", &uuid_str(7));
        assert!(can_access(&n, 9) && can_see(&n, 9) && !requires_password(&n, 9));
        si(&mut n, "accessMode", PRIVATE);
        assert!(!can_access(&n, 9) && !can_see(&n, 9) && can_see(&n, 7) && can_ui(&n, 7));
        si(&mut n, "accessMode", PROTECTED);
        assert!(requires_password(&n, 9) && !requires_password(&n, 7) && can_see(&n, 9));
        n.insert(js("authorisedUsers"), Tag::List(vec![Tag::String(js(&uuid_str(9)))].into()));
        assert!(can_access(&n, 9) && !requires_password(&n, 9) && !can_ui(&n, 9));
    }
}
