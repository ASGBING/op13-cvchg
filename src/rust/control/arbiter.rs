// SPDX-License-Identifier: GPL-2.0-only
// Unconditional single-stage Min-Vote arbiter (`MinArbiter`) inspired by Oplus Votable MIN aggregation.
//
// Every constraint producer outputs a pure upper-bound `BusMa`; `MinArbiter::arbitrate` takes the
// unconditional minimum across all active votes with zero privilege bypasses and deterministic
// tie-break attribution:
//   KernelSafety > Failsafe > CpHeadroom > Cap > TfgProtect > Thermal > OverVoltCut > VoltageCv
// Note: `Cap` breaks ties ahead of `TfgProtect`/`Thermal` because non-derating thermal ceilings
// rest at `cap`; any active thermal/T_FG derate is strictly `< cap` and wins by minimum value.

use crate::control::proto::FastProto;
use crate::units::BusMa;

pub const MAX_STEP_EMERG_PCT: i64 = 8;

/// Deterministic safety-first tie-break attribution order (highest to lowest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteSource {
    KernelSafety,
    Failsafe,
    CpHeadroom,
    TfgProtect,
    Thermal,
    OverVoltCut,
    VoltageCv,
    Cap,
}

impl VoteSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            VoteSource::KernelSafety => "KERNEL_SAFETY",
            VoteSource::Failsafe => "FAILSAFE",
            VoteSource::CpHeadroom => "CP_HEADROOM",
            VoteSource::TfgProtect => "TFG_PROTECT",
            VoteSource::Thermal => "THERMAL",
            VoteSource::OverVoltCut => "OVERVOLT_CUT",
            VoteSource::VoltageCv => "VOLTAGE_CV",
            VoteSource::Cap => "CAP",
        }
    }
}

/// Unconditional upper-bound votes evaluated by `MinArbiter` (zero privilege bypasses).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MinVotes {
    /// Active OEM hardware/connector safety upper bound (`<PROTO>_CURR/status` & `cp_fault`).
    pub kernel_safety: Option<BusMa>,
    /// Live `FAILSAFE` pullback ceiling (`vbat >= cfg.failsafe`).
    pub failsafe: Option<BusMa>,
    /// 11V/10.5V CP bus headroom protection ceiling (`CP_HEADROOM`).
    pub cp_headroom: Option<BusMa>,
    /// Read-only `T_FG` protection-board soft-derate ceiling (keeps die temp below 80.0°C `TFG_VOTER`).
    pub tfg_protect: Option<BusMa>,
    /// Velocity-PI thermal ceiling.
    pub thermal: Option<BusMa>,
    /// Emergency overvoltage / HW-trip cut ceiling (`HARD_RED` / `EMERG` / `HW_TRIP`).
    pub overvolt_cut: Option<BusMa>,
    /// Continuous voltage / CC-CV regulation target ceiling.
    pub voltage_cv: Option<BusMa>,
    /// Protocol / adapter / `BASE_MAX_VOTER` / `PR_ADAPTER_LIMIT_VOTER` effective cap.
    pub cap: Option<BusMa>,
}

/// Typed arbitration input for `MinArbiter::arbitrate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArbiterReq {
    pub votes: MinVotes,
    pub adjust: i64,
    pub wants_write: bool,
    pub force_write: bool,
    pub last_written: BusMa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArbiterDecision {
    pub target: BusMa,
    pub adjust: i64,
    pub should_write: bool,
    pub force_write: bool,
    pub win_voter: VoteSource,
}

/// Typed input for emergency / hard-red overvoltage current cut builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OvervoltCutReq {
    pub proto: FastProto,
    pub discharging: bool,
    pub ibat_ibus: BusMa,
    pub target: BusMa,
    pub last_written: BusMa,
}

pub struct MinArbiter;

impl MinArbiter {
    /// Compute the unconditional minimum across all `Some(...)` votes in `req.votes`
    /// with deterministic safety-first tie-break attribution.
    pub fn arbitrate(req: ArbiterReq) -> ArbiterDecision {
        let ranked = [
            (VoteSource::KernelSafety, req.votes.kernel_safety),
            (VoteSource::Failsafe, req.votes.failsafe),
            (VoteSource::CpHeadroom, req.votes.cp_headroom),
            (VoteSource::Cap, req.votes.cap),
            (VoteSource::TfgProtect, req.votes.tfg_protect),
            (VoteSource::Thermal, req.votes.thermal),
            (VoteSource::OverVoltCut, req.votes.overvolt_cut),
            (VoteSource::VoltageCv, req.votes.voltage_cv),
        ];

        let mut best: Option<(VoteSource, i64)> = None;
        for (src, vote_opt) in ranked {
            let Some(v) = vote_opt else {
                continue;
            };
            let ma = v.0.max(0);
            match best {
                None => best = Some((src, ma)),
                Some((_, cur_min)) if ma < cur_min => best = Some((src, ma)),
                Some(_) => {}
            }
        }

        let (win_voter, min_val) = best.unwrap_or((VoteSource::Cap, 0));
        let force_write = req.force_write || req.last_written.0 < 0;
        let should_write = if force_write {
            true
        } else if min_val != req.last_written.0 {
            req.wants_write || min_val < req.last_written.0
        } else {
            false
        };

        ArbiterDecision {
            target: BusMa(min_val),
            adjust: req.adjust,
            should_write,
            force_write,
            win_voter,
        }
    }

    fn build_overvolt_cut(req: OvervoltCutReq, step_pct: i64, apply_pps_extra: bool) -> BusMa {
        let base = if !req.discharging && req.ibat_ibus.0 > 0 && req.target.0 > req.ibat_ibus.0 {
            req.ibat_ibus.0
        } else {
            req.target.0
        };
        let mut next = base * (100 - step_pct) / 100;
        next = req.proto.overvolt_pullback(
            next,
            req.discharging,
            req.ibat_ibus,
            req.last_written,
            apply_pps_extra,
        );
        if next >= req.target.0 && req.target.0 > 0 {
            next = req.target.0 - 1;
        }
        BusMa(next.max(300))
    }

    /// Overvoltage cut generator for `HARD_RED` (`vbat >= eff.hard_red`).
    pub fn build_hard_red_cut(req: OvervoltCutReq) -> BusMa {
        Self::build_overvolt_cut(req, MAX_STEP_EMERG_PCT, true)
    }

    /// Overvoltage cut generator for `EMERG` (`vbat > eff.volt_max`).
    pub fn build_emerg_cut(req: OvervoltCutReq, exceed_mv: i64) -> (i64, BusMa) {
        let step_pct = (1 + exceed_mv / 3).clamp(1, MAX_STEP_EMERG_PCT);
        let cut = Self::build_overvolt_cut(req, step_pct, exceed_mv >= 3);
        (step_pct, cut)
    }
}
