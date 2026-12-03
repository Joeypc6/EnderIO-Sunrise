//! The bundle's own capabilities on its external faces (PowerConduit's and the liquid conduits' handlers):
//! - `ENERGY`: an energy conduit's face with an external connection takes energy when its mode accepts input and its
//!   redstone condition holds (never gives: the network pushes);
//! - `FLUIDS`: a fluid conduit's face shows its tank (normal: its own; pressurized: the network's one), drains when
//!   the face takes output, fills the pressurized network (400 mB a call) and passes an ender fill straight on;
//! - `ITEMS`: nothing (the settings slots only mirror filters).
//!
//! A conduit's contents are the network's memory; what a handler takes or gives is staged in the bundle's block
//! entity (journaled by the transaction, so a rolled-back move leaves nothing) and folded in by the bundle's tick.

use super::Sv;
use super::model::*;
use crate::util::*;
use mod_api::*;

fn bundle(host: &dyn Host, at: &BlockSide) -> Option<(Compound, Vec<Conduit>, usize)> {
    let d = face_index(at.side?);
    if !is_bundle_id(at.level.block(host, at.pos)?.id(host).unwrap_or_default()) {
        return None;
    }
    let data = host.block_entity(at.level, at.pos)?.data(host)?;
    let b = load(&data);
    Some((data, b, d))
}

fn stage(host: &mut dyn ServerHost, at: &BlockSide, key: &str, value: i32, fluid: Option<&str>) -> bool {
    let Some(e) = host.block_entity(at.level, at.pos) else { return false };
    let mut c = Compound::new();
    si(&mut c, key, value);
    if let Some(f) = fluid {
        ss(&mut c, "hz_finf", f);
    }
    e.merge_keep(host, c).is_ok()
}

pub(crate) struct BundleEnergy(pub BlockSide);

impl BundleEnergy {
    fn conduit(&self, host: &dyn Host) -> Option<(Compound, Conduit, usize)> {
        let (data, b, d) = bundle(host, &self.0)?;
        let c = b[find(&b, Base::Energy)?].clone();
        c.has_ext(d).then_some((data, c, d))
    }
}

impl EnergyHandler for BundleEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        let Some((data, c, _)) = self.conduit(&*host) else { return 0 };
        let Some(sv) = Sv::of(host, self.0.level) else { return 0 };
        (super::energy::stored_at(&sv.dim, self.0.pos, &c) + gi(&data, "hz_ein", 0)).max(0) as u32
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.conduit(&*host).map_or(0, |(_, c, _)| energy_max_io(c.def.tier.min(2)) as u32)
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((data, c, d)) = self.conduit(&*host) else { return 0 };
        if amount == 0 || !accepts_input(c.mode(d)) {
            return 0;
        }
        let pos = self.0.pos;
        let Some(mut sv) = Sv::of(host, self.0.level) else { return 0 };
        if !super::nets::rs_met(&mut sv, pos, c.rs_mode(d), c.rs_color(d)) {
            return 0;
        }
        let max = energy_max_io(c.def.tier.min(2));
        let pending = gi(&data, "hz_ein", 0);
        let room = (max - super::energy::stored_at(&sv.dim, pos, &c) - pending).max(0);
        let take = room.min(amount.min(i32::MAX as u32) as i32);
        if take > 0 && stage(sv.host, &self.0, "hz_ein", pending + take, None) { take as u32 } else { 0 }
    })())
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        0
    })())
    }
}

pub(crate) struct BundleFluids(pub BlockSide);

impl BundleFluids {
    fn conduit(&self, host: &dyn Host) -> Option<(Compound, Conduit, usize)> {
        let (data, b, d) = bundle(host, &self.0)?;
        let c = b[find(&b, Base::Fluid)?].clone();
        c.has_ext(d).then_some((data, c, d))
    }

    /// (fluid, amount after the staged moves, capacity).
    fn view(&self, host: &mut dyn ServerHost) -> Option<(Option<String>, i32, i32, Conduit, usize, Compound)> {
        let (data, c, d) = self.conduit(&*host)?;
        let sv = Sv::of(host, self.0.level)?;
        let (f, a, cap) = super::fluids::view(&sv.dim, self.0.pos, &c);
        let a = (a + gi(&data, "hz_fin", 0) - gi(&data, "hz_fout", 0)).max(0);
        let f = f.or_else(|| gs(&data, "hz_finf"));
        Some((f, a, cap, c, d, data))
    }
}

impl ResourceHandler<FluidResource> for BundleFluids {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        usize::from(self.conduit(&*host).is_some())
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let (f, a, _, c, _, _) = self.view(host).filter(|_| index == 0)?;
        if c.def.tier == 2 || a <= 0 {
            return None;
        }
        super::fluids::resource(&*host, &f?)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        match self.view(host).filter(|_| index == 0) {
            Some((_, a, _, c, _, _)) if c.def.tier < 2 => a.max(0) as u32,
            _ => 0,
        }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _resource: Option<&FluidResource>) -> u32 {
        match self.view(host).filter(|_| index == 0) {
            Some((_, _, cap, c, d, _)) => {
                if c.def.tier == 2 {
                    (super::fluids::fluid_max_io(2) as f32 * c.fluid_speed(&*host, d)) as u32
                } else {
                    cap.max(0) as u32
                }
            }
            None => 0,
        }
    }

    fn insert_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((f, a, cap, c, d, data)) = self.view(host).filter(|_| index == 0) else { return 0 };
        if amount == 0 || !accepts_input(c.mode(d)) {
            return 0;
        }
        let Some(fluid) = super::fluids::id_of(&*host, resource) else { return 0 };
        let pos = self.0.pos;
        match c.def.tier {
            // LiquidConduit.fill: 0 (normal conduits only pull).
            0 => 0,
            // AdvancedLiquidConduitNetwork.fill: 400 a call, into the one tank.
            1 => {
                if f.as_deref().is_some_and(|g| g != fluid) && a > 0 {
                    return 0;
                }
                let take = (amount.min(i32::MAX as u32) as i32).min(super::fluids::fluid_max_io(1)).min(cap - a).max(0);
                let pending = gi(&data, "hz_fin", 0);
                if take > 0 && stage(host, &self.0, "hz_fin", pending + take, Some(&fluid)) { take as u32 } else { 0 }
            }
            // EnderLiquidConduitNetwork.fill: straight on to the targets, in this transaction.
            _ => {
                let Some(mut sv) = Sv::of(host, self.0.level) else { return 0 };
                let Some(id) = super::nets::net_of(&sv.dim, pos, Base::Fluid) else { return 0 };
                super::fluids::fill_from(&mut sv, id, (pos, d), &fluid, amount.min(i32::MAX as u32) as i32, true).max(0) as u32
            }
        }
    })())
    }

    fn extract_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((f, a, _, c, d, data)) = self.view(host).filter(|_| index == 0) else { return 0 };
        if c.def.tier == 2 || !accepts_output(c.mode(d)) {
            return 0;
        }
        let Some(fluid) = super::fluids::id_of(&*host, resource) else { return 0 };
        if f.as_deref() != Some(fluid.as_str()) {
            return 0;
        }
        let limit = if c.def.tier == 1 { super::fluids::fluid_max_io(1) } else { i32::MAX };
        let take = (amount.min(i32::MAX as u32) as i32).min(a).min(limit).max(0);
        let pending = gi(&data, "hz_fout", 0);
        if take > 0 && stage(host, &self.0, "hz_fout", pending + take, None) { take as u32 } else { 0 }
    })())
    }
}

/// No slots to any side.
pub(crate) struct NoItems;

impl ResourceHandler<ItemResource> for NoItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        0
    }
    fn resource(&self, _host: &mut dyn ServerHost, _index: usize) -> Option<ItemResource> {
        None
    }
    fn amount(&self, _host: &mut dyn ServerHost, _index: usize) -> u32 {
        0
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&ItemResource>) -> u32 {
        0
    }
    fn insert_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &ItemResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        0
    })())
    }
    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &ItemResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        0
    })())
    }
}
