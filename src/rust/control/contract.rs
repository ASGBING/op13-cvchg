// SPDX-License-Identifier: GPL-2.0-only
// Pure zero-I/O observation inputs, declarative desired-hardware outputs, and tail-CSV tracker
// shared between the charging control engine and the thin declarative I/O shell (`control/mod.rs`).

use crate::control::proto::FastProto;
use crate::control::thresholds::{
    KernelSafetyParseResult, LadderMode, PpsUnlockStat, SvoocStat, TfgStat, WarmStat,
};
use crate::sys::BatteryLog;

/// Low-frequency CSV tail sampling cadence (ms) after leaving `Active` / `AdspVoocAssist`
/// while an already-engaged charging session remains online (`Idle` or `Hold(*)`).
pub const STOCK_CSV_INTERVAL_MS: u64 = 10_000;
/// Sustained near-zero charging current threshold (mA) for full-charge / bypass tail quiesce.
pub const STOCK_CSV_QUIET_MAX_IBAT_MA: i64 = 50;
/// Hysteresis charging current threshold (mA) to un-quiesce tail CSV logging if charging resumes.
pub const STOCK_CSV_RESUME_IBAT_MA: i64 = 150;
/// Duration (ms) of sustained full-charge (`ui_soc >= 100`) or `bypass` quiescence before
/// stopping periodic `stock_tail` rows (prevents overnight idle bloat & chart compression).
pub const STOCK_CSV_QUIET_STOP_MS: u64 = 60_000;

#[derive(Clone, Debug, Default)]
pub struct StartupObs {
    pub now_ms: u64,
    pub dry_run: bool,
    pub cvchg_loaded: bool,
    pub init_temp: Option<i64>,
    pub ht_hold_exists: bool,
    pub plc_on: bool,
    pub plc_status: String,
    pub warm_stat: Option<WarmStat>,
    pub svooc_stat: Option<SvoocStat>,
}

#[derive(Clone, Debug, Default)]
pub struct HealthSample {
    pub puc_stat: Option<String>,
    pub warm_stat_raw: Option<String>,
    pub pdo_stat: Option<String>,
    pub svooc_stat_raw: Option<String>,
    pub pps_unlock_stat_raw: Option<String>,
    pub ladder_mode: LadderMode,
    pub full_hook_on: bool,
    pub warm_hook_on: bool,
    pub pdo_hook_on: bool,
    pub pps_unlock_on: bool,
    pub svooc_full_on: bool,
    pub svooc_warm_on: bool,
    pub svooc_init_cap_ma: i64,
    pub shell_inject_on: bool,
}

#[derive(Clone, Debug)]
pub struct TickObs {
    pub now_ms: u64,
    pub usb_online: Option<bool>,
    pub batt: Option<BatteryLog>,
    pub adapter_power: i64,
    pub cpa_power: i64,
    pub adapter_imax: i64,
    pub ufcs_base_max: i64,
    pub warm_stat: Option<WarmStat>,
    pub svooc_stat: Option<SvoocStat>,
    pub tfg_stat: Option<TfgStat>,
    pub pps_unlock_stat: Option<PpsUnlockStat>,
    pub cvchg_loaded: bool,
    pub plc_on: bool,
    pub plc_status: String,
    pub ht_hold_exists: bool,
    pub kernel_safety: KernelSafetyParseResult,
    pub health: Option<HealthSample>,
    /// Pre-evaluated night thermal window flag (computed by shell from locked local wall-clock).
    pub night_active: bool,
}

impl Default for TickObs {
    fn default() -> Self {
        Self {
            now_ms: 0,
            usb_online: Some(true),
            batt: None,
            adapter_power: 0,
            cpa_power: 0,
            adapter_imax: 0,
            ufcs_base_max: 0,
            warm_stat: None,
            svooc_stat: None,
            tfg_stat: None,
            pps_unlock_stat: None,
            cvchg_loaded: true,
            plc_on: false,
            plc_status: String::new(),
            ht_hold_exists: false,
            kernel_safety: KernelSafetyParseResult::default(),
            health: None,
            night_active: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvRowData {
    pub soc: i64,
    pub vbat_mv: i64,
    pub ibat_ma: i64,
    pub temp01: i64,
    pub vbus_mv: i64,
    pub chgtype: i64,
    pub target_ma: i64,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlOut {
    Released {
        clear_proto_disables: bool,
    },
    Active {
        proto: FastProto,
        bus_ma: i64,
        force_write: bool,
    },
    /// ADSP/SOCCP SVOOC AP-side thermal/warm assist: drives only `VOOC_CURR` + `COOL_DOWN=0`
    /// (with optional `svooc_warm_hook` 49.5°C & `shell_back` injection; never touches `FV_MAX`,
    /// `GAUGE_UPDATE`, or `full`/`ladder`/`pdo`/`svooc_full`).
    AdspAssist {
        vooc_curr_ma: i64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesiredHooks {
    pub full: bool,
    pub ladder: LadderMode,
    pub ladder_mv: i64,
    pub warm: bool,
    pub pdo: bool,
    pub pps_unlock_55w: bool,
    pub pps_unlock_canary: bool,
    pub pps_ibat_target_ma: i64,
    pub svooc_full: bool,
    pub svooc_warm: bool,
    /// Pre-armed first-handshake SVOOC unlock cap (`svooc_init_cap_ma`, 0 = off).
    pub svooc_init_cap_ma: i64,
    pub shell_inject_val: Option<i64>,
}

impl DesiredHooks {
    #[cfg(test)]
    pub const fn any_kernel_hook(self) -> bool {
        self.full
            || self.ladder.is_active()
            || self.warm
            || self.pdo
            || self.pps_unlock_55w
            || self.svooc_full
            || self.svooc_warm
            || self.svooc_init_cap_ma > 0
    }
}

/// Declarative desired hardware actuator state, reconciled idempotently by the I/O shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesiredHw {
    pub control: ControlOut,
    pub chg_disable: bool,
    pub apply_proto_switches: bool,
    pub ht_hold: bool,
    pub fv_target: i64,
    pub gauge_rate: i64,
    pub hooks: DesiredHooks,
}

/// Rare edge-triggered side effects alongside declarative `DesiredHw`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TickEvent {
    Log(String),
    Csv(CsvRowData),
    RearmGauge(i64),
    TimerReset(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickOutput {
    pub hw: DesiredHw,
    pub events: Vec<TickEvent>,
    pub sleep_ms: u64,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateSnapshot {
    pub phase: &'static str,
    pub engaged: bool,
    pub cv_only: bool,
    pub target_ma: i64,
    pub ceiling_ma: i64,
    pub thermal_pred: i64,
    pub timer_count: i64,
    pub drop_count: i64,
    pub proto_replug_mask: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThermalSnapshot {
    pub temp01: i64,
    pub pred: i64,
    pub ith_cur: i64,
    pub ceil: i64,
}

/// Typed sample passed to `StockCsvTracker` on non-active ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockCsvSample {
    pub now_ms: u64,
    pub ui_soc: i64,
    pub ibat_ma: i64,
    pub discharging: bool,
    pub phase: &'static str,
}

/// Pure session-scoped tracker that keeps CSV curves continuous at low frequency after
/// leaving `Active` / `AdspVoocAssist`, avoiding duplicate rows, preventing overnight
/// zero-current idle bloat, and never polluting unengaged 5V/PD/DCP sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StockCsvTracker {
    pub armed: bool,
    pub has_emitted: bool,
    pub last_csv_ms: u64,
    pub last_soc: Option<i64>,
    pub last_phase: Option<&'static str>,
    pub quiet_since_ms: Option<u64>,
    pub quiesced: bool,
}

impl StockCsvTracker {
    pub fn arm(&mut self) {
        self.armed = true;
        self.quiet_since_ms = None;
        self.quiesced = false;
    }

    pub fn observe_emitted(&mut self, now_ms: u64, ui_soc: i64, phase: &'static str) {
        if self.last_phase != Some(phase) {
            self.quiet_since_ms = None;
            self.quiesced = false;
        }
        self.has_emitted = true;
        self.last_csv_ms = now_ms;
        self.last_soc = Some(ui_soc);
        self.last_phase = Some(phase);
    }

    /// Evaluate whether a non-active `stock_tail` row should be emitted for `s`, updating
    /// full-charge / bypass quiescence state deterministically on virtual `s.now_ms`.
    pub fn step_tail(&mut self, s: StockCsvSample) -> bool {
        if !self.armed {
            return false;
        }
        let phase_changed = self.last_phase != Some(s.phase);
        let soc_changed = self.last_soc != Some(s.ui_soc);
        let is_bypass = s.phase == "bypass";
        let quiet_zone = s.ui_soc >= 100 || is_bypass;
        let quiet_curr = s.discharging || s.ibat_ma <= STOCK_CSV_QUIET_MAX_IBAT_MA;
        let active_resume = !s.discharging && s.ibat_ma >= STOCK_CSV_RESUME_IBAT_MA;

        if self.quiesced {
            let wake = phase_changed
                || active_resume
                || (!is_bypass && s.ui_soc < 100)
                || (is_bypass && soc_changed);
            if !wake {
                return false;
            }
            self.quiesced = false;
            self.quiet_since_ms = None;
        }

        if phase_changed {
            self.quiet_since_ms = None;
        }

        if quiet_zone && quiet_curr {
            match self.quiet_since_ms {
                None => self.quiet_since_ms = Some(s.now_ms),
                Some(since) => {
                    if s.now_ms.saturating_sub(since) >= STOCK_CSV_QUIET_STOP_MS {
                        self.quiesced = true;
                        if phase_changed || soc_changed {
                            self.observe_emitted(s.now_ms, s.ui_soc, s.phase);
                            return true;
                        }
                        return false;
                    }
                }
            }
        } else {
            self.quiet_since_ms = None;
        }

        let due = !self.has_emitted
            || s.now_ms.saturating_sub(self.last_csv_ms) >= STOCK_CSV_INTERVAL_MS
            || soc_changed
            || phase_changed;
        if due {
            self.observe_emitted(s.now_ms, s.ui_soc, s.phase);
        }
        due
    }
}
