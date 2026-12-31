import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_NOTIFY_CONFIG,
  aggregateMessages,
  evaluateNotification,
  extractMeetingLink,
  extractNotifyQuickActions,
  extractOtpCode,
  getAppNotifyPolicy,
  getPillNotifySummary,
  setAppNotifyPolicy,
  togglePriorityApp,
} from "../src/lib/notifications.ts";

const makeMsg = (overrides = {}) => ({
  id: 1,
  app: "Codex",
  aumid: "openai.codex",
  title: "构建完成",
  body: "任务已结束",
  ts: 1_700_000_000_000,
  ...overrides,
});

test("evaluateNotification supports popup, inbox downgrade, and block", () => {
  const cfg = {
    ...DEFAULT_NOTIFY_CONFIG,
    mode: "all",
    mutedApps: ["noisy.app"],
    silentApps: ["weekly.report"],
    silentKeywords: ["促销", "广告"],
  };
  assert.equal(evaluateNotification(makeMsg(), cfg), "popup");
  assert.equal(evaluateNotification(makeMsg({ aumid: "noisy.app", app: "Noisy" }), cfg), "block");
  assert.equal(evaluateNotification(makeMsg({ aumid: "weekly.report", app: "Report" }), cfg), "inbox");
  assert.equal(
    evaluateNotification(makeMsg({ title: "限时促销活动", body: "立即查看" }), cfg),
    "inbox"
  );
  assert.equal(
    evaluateNotification(makeMsg({ body: "包含 广告 内容" }), cfg),
    "inbox"
  );
});

test("evaluateNotification follows Windows Focus and snooze while honoring priority apps", () => {
  const now = 1_700_000_000_000;
  const cfg = {
    ...DEFAULT_NOTIFY_CONFIG,
    mode: "all",
    priorityApps: ["urgent.app"],
    followWindowsFocus: true,
    snoozeUntil: null,
  };

  assert.equal(
    evaluateNotification(makeMsg({ aumid: "normal.app" }), cfg, { focusActive: true, now }),
    "inbox"
  );
  assert.equal(
    evaluateNotification(makeMsg({ aumid: "urgent.app" }), cfg, { focusActive: true, now }),
    "popup"
  );
  assert.equal(
    evaluateNotification(
      makeMsg({ aumid: "normal.app" }),
      { ...cfg, followWindowsFocus: false },
      { focusActive: true, now }
    ),
    "popup"
  );
  assert.equal(
    evaluateNotification(
      makeMsg({ aumid: "normal.app" }),
      { ...cfg, snoozeUntil: now + 60_000 },
      { focusActive: false, now }
    ),
    "inbox"
  );
  assert.equal(
    evaluateNotification(
      makeMsg({ aumid: "urgent.app" }),
      { ...cfg, snoozeUntil: now + 60_000 },
      { focusActive: false, now }
    ),
    "popup"
  );
  // Expired snooze resumes normal popup.
  assert.equal(
    evaluateNotification(
      makeMsg({ aumid: "normal.app" }),
      { ...cfg, snoozeUntil: now - 1 },
      { focusActive: false, now }
    ),
    "popup"
  );
});

test("app policy transitions stay consistent across popup, inbox, block, and priority", () => {
  const app = { appKey: "com.example.mail", label: "Mail" };
  let cfg = { ...DEFAULT_NOTIFY_CONFIG, mode: "ai" };
  assert.equal(getAppNotifyPolicy(app, cfg), "block");

  cfg = { ...cfg, ...setAppNotifyPolicy(cfg, app, "popup") };
  assert.equal(getAppNotifyPolicy(app, cfg), "popup");

  cfg = { ...cfg, ...togglePriorityApp(cfg, app.appKey) };
  assert.ok(cfg.priorityApps?.includes(app.appKey));

  cfg = { ...cfg, ...setAppNotifyPolicy(cfg, app, "inbox") };
  assert.equal(getAppNotifyPolicy(app, cfg), "inbox");
  assert.ok(!cfg.priorityApps?.includes(app.appKey));

  cfg = { ...cfg, ...setAppNotifyPolicy(cfg, app, "block") };
  assert.equal(getAppNotifyPolicy(app, cfg), "block");
});

test("extractOtpCode requires clear context, unique match, and rejects order numbers", () => {
  assert.equal(extractOtpCode("【某平台】您的登录验证码是 482910，5分钟内有效。"), "482910");
  assert.equal(extractOtpCode("Your verification code is 7391."), "7391");
  // Order number without OTP context -> null
  assert.equal(extractOtpCode("您的订单号 20261231 已发货"), null);
  // Order number alongside OTP -> extracts only the real OTP
  assert.equal(extractOtpCode("订单号 889900 支付确认，验证码 615204，5分钟有效"), "615204");
  // Ambiguous multiple candidate codes -> null (safe fallback)
  assert.equal(extractOtpCode("安全码 123456 或 654321 请核对"), null);
});

test("extractMeetingLink allows only trusted HTTPS meeting domains", () => {
  assert.deepEqual(
    extractMeetingLink("产品评审即将开始，入会链接：https://meeting.tencent.com/dm/abc123。"),
    { url: "https://meeting.tencent.com/dm/abc123", label: "腾讯会议" }
  );
  assert.deepEqual(
    extractMeetingLink("Join Teams: https://teams.microsoft.com/l/meetup-join/xyz)"),
    { url: "https://teams.microsoft.com/l/meetup-join/xyz", label: "Teams" }
  );
  assert.deepEqual(
    extractMeetingLink("飞书会议 https://vc.feishu.cn/j/99887766"),
    { url: "https://vc.feishu.cn/j/99887766", label: "飞书会议" }
  );
  // Reject non-HTTPS and untrusted domains
  assert.equal(extractMeetingLink("http://meeting.tencent.com/dm/abc123"), null);
  assert.equal(extractMeetingLink("https://evil-meeting.example.com/join/123"), null);
  assert.equal(extractMeetingLink("https://meeting.tencent.com.evil.org/dm/123"), null);
});

test("extractNotifyQuickActions combines title and body", () => {
  const qa = extractNotifyQuickActions({
    title: "安全验证",
    body: "动态码 904821，请勿泄露",
  });
  assert.equal(qa.otpCode, "904821");
  assert.equal(qa.meeting, null);
});

test("in-island read state excludes message from pill unread summary while retaining item", () => {
  const unread = makeMsg({ id: 1, read: false });
  const read = makeMsg({ id: 2, title: "另一条", read: true });
  const groups = aggregateMessages([unread, read]);
  assert.equal(groups[0].totalCount, 2);
  assert.equal(groups[0].unreadCount, 1);

  const summary = getPillNotifySummary([unread, read]);
  assert.equal(summary?.count, 1);
  assert.equal(getPillNotifySummary([read]), null);
});
