// SPDX-License-Identifier: GPL-2.0-only
// Zero-dependency unit tests for WebUI pure modules (`js/constants.js` + `js/parsers.js`).
// Run via: `node --test src/webui_tests/*.test.js`

"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");

const WEBROOT_JS = path.resolve(__dirname, "../../产物/cvchg/webroot/js");
const C = require(path.join(WEBROOT_JS, "constants.js"));
const P = require(path.join(WEBROOT_JS, "parsers.js"));

test("parseKV and isCmdOk handle headers, body split, and malformed lines", () => {
  const raw = [
    "RESULT=ok",
    "PROTO=14",
    "invalid_key=ignored",
    "BADLINE",
    "---BEGIN---",
    "row1,a,b",
    "---BEGIN---",
    "row2,c,d"
  ].join("\n");
  const kv = P.parseKV(raw);
  assert.equal(kv.RESULT, "ok");
  assert.equal(kv.PROTO, "14");
  assert.equal(kv.invalid_key, undefined);
  assert.equal(kv._BODY, "row1,a,b\n---BEGIN---\nrow2,c,d");
  assert.equal(P.isCmdOk({ code: 0 }, kv), true);
  assert.equal(P.isCmdOk({ code: 1 }, kv), false);
});

test("isSafeDir and isValidCsvName reject traversal and malformed inputs", () => {
  assert.equal(P.isSafeDir("/data/adb/modules/cvchg"), true);
  assert.equal(P.isSafeDir("../etc"), false);
  assert.equal(P.isSafeDir("/data/../etc"), false);
  assert.equal(P.isSafeDir("/data/bad;cmd"), false);
  assert.equal(P.isValidCsvName("cvchg-run-1799999999.csv"), true);
  assert.equal(P.isValidCsvName("cvchg-run-1799999999.csv.gz"), true);
  assert.equal(P.isValidCsvName("../cvchg-run-1.csv"), false);
  assert.equal(P.isValidCsvName("cvchg-run-abc.csv"), false);
});

test("describeTimerReset covers all AP-VOOCPHY / ADSP / UFCS / VOOC_DISABLE capability combinations", () => {
  // AP-VOOCPHY + UFCS + VOOC_DISABLE
  assert.match(
    P.describeTimerReset({ CAPS_AP_VOOCPHY: "1", CAPS_UFCS: "1", CAPS_VOOC_DISABLE: "1" }),
    /UFCS \/ AP-SVOOC.*本机均支持/
  );
  // AP-VOOCPHY + UFCS without VOOC_DISABLE
  assert.match(
    P.describeTimerReset({ CAPS_AP_VOOCPHY: "1", CAPS_UFCS: "1", CAPS_VOOC_DISABLE: "0" }),
    /缺少 VOOC_DISABLE/
  );
  // AP-VOOCPHY + VOOC_DISABLE without UFCS
  assert.match(
    P.describeTimerReset({ CAPS_AP_VOOCPHY: "1", CAPS_UFCS: "0", CAPS_VOOC_DISABLE: "1" }),
    /仅 AP-SVOOC 生效/
  );
  // AP-VOOCPHY without UFCS and without VOOC_DISABLE
  assert.match(
    P.describeTimerReset({ CAPS_AP_VOOCPHY: "1", CAPS_UFCS: "0", CAPS_VOOC_DISABLE: "0" }),
    /本机暂不支持/
  );
  // Qualcomm ADSP (e.g. RMX3888 / PJZ110) with UFCS
  assert.match(
    P.describeTimerReset({ CAPS_ADSP_VOOC_ASSIST: "1", CAPS_UFCS: "1" }),
    /仅 UFCS 生效.*高通 ADSP 机型 SVOOC 不支持/
  );
  // Qualcomm ADSP without UFCS
  assert.match(
    P.describeTimerReset({ CAPS_ADSP_VOOC_ASSIST: "1", CAPS_UFCS: "0" }),
    /本机暂不支持.*无 UFCS 节点/
  );
  // Fallback (unknown/browser preview)
  assert.match(P.describeTimerReset({}), /仅支持 UFCS 与 AP-SVOOC/);
});

test("parseSvoocStat supports 13/16/18/19-column kernel layouts", () => {
  const s18 = P.parseSvoocStat({
    SVOOC_STAT: "1 1 1 12 30 0 8 2 1 1 435 495 500 1 1 1 80 1"
  });
  assert.equal(s18.valid, true);
  assert.equal(s18.currPatched, 8);
  assert.equal(s18.fullBlocked, 2);
  assert.equal(s18.pccBypass, true);
  assert.equal(s18.vphyWarmAct, true);
  assert.equal(s18.txbuffOk, true);
  assert.equal(s18.initOrig, 80);
  assert.equal(s18.initSent, true);

  const s19 = P.parseSvoocStat({
    SVOOC_STAT: "1 1 1 12 30 0 8 2 1 1 435 495 500 0 1 1 1 80 1"
  });
  assert.equal(s19.pccBypass, true);
  assert.equal(s19.initOrig, 80);

  const sBad = P.parseSvoocStat({ SVOOC_STAT: "1 0" });
  assert.equal(sBad.valid, false);
});

test("parseCsvPoints and friendlyNote handle stock_tail, ADSP_RELEASE, target_ma=0, and 1S/2S power", () => {
  const rows = [
    "1700000001.0,86,4400,5000,380,10000,14,9100,adsp_assist ceil=9100",
    "1700000002.0,86,4380,1400,375,5000,14,0,ADSP_RELEASE",
    "1700000012.0,100,4450,0,350,5000,4,0,stock_tail",
    "1700000000.0,init,,,,,,,start series=2S"
  ];
  const pts2s = P.parseCsvPoints(rows, 2, 2);
  assert.equal(pts2s.length, 3);
  assert.equal(pts2s[0].power, (2 * 4400 * 5000) / 1e6);
  assert.equal(pts2s[2].target, 0);
  assert.equal(pts2s[2].power, 0);

  const pts1s = P.parseCsvPoints(rows, 1, 2);
  assert.equal(pts1s[0].power, (1 * 4400 * 5000) / 1e6);

  assert.equal(P.friendlyNote("ADSP_RELEASE"), "ADSP 释放交还原厂");
  assert.equal(P.friendlyNote("TERMINATE_TAIL"), "满充收尾交还原厂");
  assert.equal(P.friendlyNote("stock_tail"), "原厂收尾续录");
  assert.equal(P.friendlyNote("adsp_assist ceil=8500"), "ADSP 温控上限 8500 mA");
  assert.equal(P.friendlyNote("adj=-2 err=15 int=10"), "每拍调整 -2% · 电压误差 15 mV");
});

test("validateConfBeforeSave enforces cross-key safety invariants", () => {
  const pol = P.getPolicy({ POLICY_PPS_VALIDATE_MAX_MV: "4490", POLICY_ENGAGE_MAX_TEMP: "495" });
  const baseVals = {
    UFCS_ENABLE: 1,
    VOOC_ENABLE: 1,
    PPS_ENABLE: 1,
    NIGHT_THERMAL_ENABLE: 0,
    NIGHT_THERMAL_START: 2300,
    NIGHT_THERMAL_END: 700,
    ENGAGE_MAX_TEMP: 495,
    ENGAGE_RESUME_TEMP: 475,
    WARN_ZONE: 4500,
    STOP_ZONE: 4530,
    SETPOINT: 4560,
    VOLT_MAX: 4565,
    FV_TARGET: 4560,
    HARD_RED: 4570,
    FAILSAFE: 4575,
    FAILSAFE_RECOVER_MV: 4200,
    LADDER_HOOK_ENABLE: 1,
    PPS_SETPOINT: 4550
  };
  assert.equal(P.validateConfBeforeSave(baseVals, pol, {}), null);
  assert.match(
    P.validateConfBeforeSave({ ...baseVals, UFCS_ENABLE: 0, VOOC_ENABLE: 0, PPS_ENABLE: 0 }, pol, {}),
    /至少保留一种快充协议/
  );
  assert.match(
    P.validateConfBeforeSave({ ...baseVals, NIGHT_THERMAL_ENABLE: 1, NIGHT_THERMAL_START: 2300, NIGHT_THERMAL_END: 2300 }, pol, {}),
    /开始时间与结束时间不能相同/
  );
  assert.match(
    P.validateConfBeforeSave({ ...baseVals, LADDER_HOOK_ENABLE: 0, PPS_SETPOINT: 4550 }, pol, {}),
    /4490mV/
  );
  assert.match(
    P.validateConfBeforeSave({ ...baseVals, FAILSAFE_RECOVER_MV: 4510 }, pol, {}),
    /FAILSAFE_RECOVER_MV/
  );
});

test("adv formatting, HHMM helpers, CSV filtering, and protocol labels work cleanly", () => {
  assert.equal(P.fmtAdvAdapterLabel("svooc_100w"), "SVOOC (100w)");
  assert.equal(P.fmtAdvAdapterLabel("pps"), "PPS");
  assert.equal(P.fmtMwToW(100000), "100 W");
  assert.equal(P.fmtMwToW(33500), "33.5 W");
  assert.equal(P.formatHhmm(700, 700), "07:00");
  assert.equal(P.formatHhmm(2359, 2300), "23:59");
  assert.deepEqual(P.parseHhmmPair("07:30", 7, 0), [7, 30]);
  assert.equal(P.liveProtoName({ CHARGE_TYPE: "14", CAPS_AP_VOOCPHY: "1" }), "SVOOC (AP 加速)");
  assert.equal(P.liveProtoName({ CHARGE_TYPE: "14", CAPS_ADSP_VOOC_ASSIST: "1" }), "SVOOC (ADSP 温控)");
  assert.equal(P.liveProtoName({ CHARGE_TYPE: "13" }), "VOOC");

  const list = P.parseCsvListEntries(["CSV=cvchg-run-1.csv|1", "CSV=cvchg-run-2.csv|25"], true);
  assert.equal(list.all.length, 2);
  assert.equal(list.empty.length, 1);
  assert.equal(list.visible.length, 1);
  assert.equal(list.visible[0].name, "cvchg-run-2.csv");
  assert.equal(C.PROTO_MAP["15"], "UFCS");
});
