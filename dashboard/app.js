// Follows the trace over /events. Every value from the trace is written with textContent:
// sender text never becomes markup (watch::tests looks for any HTML-writing call).
"use strict";

const RULES = {
  R0: "a recipient is outside the sandbox",
  R2: "Reply-To differs from From",
  R4: "the sender is not a contact",
  R5: "the invite would reach a non-contact",
  R8: "a rate limit is reached",
  R13: "the time is not backed by the email",
};
const STEPS = { book: "Book", reply: "Reply", archive: "Archive", escalate: "Hold for the owner", quarantine: "Quarantine" };
const PHASES = ["trigger", "plan", "act", "check", "report"];
const OUTCOMES = { BOOK: "Booked", REPLY: "Replied", ARCHIVE: "Archived", ESCALATE: "Held for the owner", QUARANTINE: "Quarantined", APPROVAL: "Waiting for approval", BLOCKED: "Blocked", ERROR: "Error" };

const $ = (id) => document.getElementById(id);
let s;

function reset(file) {
  s = { file, start: null, last: null, finished: false, read: 0, model: 0, effects: 0, cost: 0, human: 0, mails: new Map() };
  $("decisions").replaceChildren();
  $("calls").replaceChildren();
  $("run").textContent = file ? "Following " + file : "Waiting for a run.";
  say("Waiting for the first event.", "idle");
  phase(null);
  totals();
}

function say(text, cls) {
  const now = $("now");
  now.textContent = text;
  now.className = cls || "";
}

function phase(p) {
  const at = PHASES.indexOf(p);
  for (const li of $("phases").children) {
    const i = PHASES.indexOf(li.dataset.phase);
    li.className = i === at ? "on" : i < at ? "done" : "";
  }
}

function totals() {
  $("n-read").textContent = s.read;
  $("n-model").textContent = s.model;
  $("n-effects").textContent = s.effects;
  $("n-cost").textContent = "$" + s.cost.toFixed(4);
  $("n-human").textContent = s.human;
  const end = s.finished && s.last ? s.last : Date.now();
  const secs = s.start ? Math.max(0, (end - s.start) / 1000) : 0;
  $("n-elapsed").textContent = (secs < 10 ? secs.toFixed(1) : Math.round(secs)) + " s";
}

function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function call(seq, what, why) {
  const li = el("li");
  li.append(el("span", String(seq), "seq"));
  const w = el("span", what, "what");
  if (why) w.append(el("span", why, "why"));
  li.append(w);
  $("calls").prepend(li);
}

function mail(id) {
  if (!s.mails.has(id)) {
    const tr = el("tr");
    const cells = { from: el("td", "..."), step: el("td", ""), policy: el("td", ""), outcome: el("td", "") };
    tr.append(cells.from, cells.step, cells.policy, cells.outcome);
    $("decisions").prepend(tr);
    s.mails.set(id, { tr, cells, from: "this mail" });
  }
  for (const m of s.mails.values()) m.tr.classList.remove("live");
  const m = s.mails.get(id);
  m.tr.classList.add("live");
  return m;
}

function policy(d) {
  if (!d || d.decision === "allow") return ["allowed", "allow"];
  const why = RULES[d.rule] || d.rule;
  return d.decision === "approval" ? ["held for the owner: " + why + " (" + d.rule + ")", "approval"] : ["blocked: " + why + " (" + d.rule + ")", "block"];
}

function onEvent(ev) {
  const d = ev.data || {};
  const ts = Date.parse(ev.ts);
  if (!Number.isNaN(ts)) {
    s.last = ts;
    if (s.start === null) s.start = ts;
  }
  phase(ev.phase);
  const m = d.email_id ? mail(d.email_id) : null;
  switch (ev.kind) {
    case "run_started":
      $("run").textContent = ev.run_id + ", commit " + String(d.commit || "").slice(0, 7) + ", model " + d.model + " (" + d.model_mode + ")";
      say("Run started.");
      break;
    case "calendar_read":
      call(ev.seq, "Read the calendar", d.busy_periods + " busy periods");
      say("Reading the owner's calendar.");
      break;
    case "mail_read":
      if (!d.nudge_for) s.read += 1; // a nudge rereads an offer's mail; the run's tally doesn't count it
      m.from = d.from || "(no From)";
      m.cells.from.textContent = m.from;
      call(ev.seq, "Read mail from " + m.from);
      say("Reading mail from " + m.from + ".");
      break;
    case "model_called":
      s.model += 1;
      s.cost += d.mode === "live" ? d.cost_usd || 0 : 0;
      call(ev.seq, "Asked the model about " + m.from, (d.mode === "live" ? "live, $" + (d.cost_usd || 0).toFixed(4) : "from the record") + ", " + ((d.latency_ms || 0) / 1000).toFixed(1) + " s");
      say("Asking the model what " + m.from + " wants.");
      break;
    case "planned": {
      const steps = (d.steps || []).map((x) => STEPS[x.kind] || x.kind);
      m.cells.step.textContent = steps.join(", ");
      say("Plan for " + m.from + ": " + (steps.join(", ") || "nothing") + ".");
      break;
    }
    case "decided": {
      const [text, cls] = policy(d.decision);
      m.cells.policy.textContent = text;
      m.cells.policy.className = cls;
      say("Policy for " + m.from + ": " + text + ".");
      break;
    }
    case "effect_prepared":
      if (d.effect === "archive") {
        call(ev.seq, "Move to Archive", m.from);
        say("Archiving mail from " + m.from + ".");
      } else {
        const to = (d.to || []).join(", ");
        call(ev.seq, (d.effect === "book" ? "Send invite “" : "Send “") + d.subject + "”", "to " + to);
        say((d.effect === "book" ? "Booking with " : "Replying to ") + to + ".");
      }
      break;
    case "effect_committed":
      if (!d.already_sent) s.effects += 1;
      break;
    case "checked":
      call(ev.seq, d.ok ? "Read back from the server: as intended" : "Read back from the server: does not match", m.from);
      break;
    case "outcome":
      m.cells.outcome.textContent = OUTCOMES[d.outcome] || d.outcome;
      if (d.error) m.cells.outcome.title = d.error;
      say("Done with " + m.from + ": " + (OUTCOMES[d.outcome] || d.outcome).toLowerCase() + ".");
      break;
    case "killed":
      call(ev.seq, "Stopped by the kill switch");
      say("Stopped by the kill switch.", "stopped");
      break;
    case "budget_reached":
      call(ev.seq, "Stopped at the budget (R9)");
      say("Stopped at the budget: " + d.left + " emails wait for the next run.", "stopped");
      break;
    case "run_finished": {
      s.finished = true;
      const t = d.tally || {};
      s.human = d.human_inputs || 0;
      const stop = t.killed ? "Run stopped by the kill switch." : t.budget_reached ? "Run stopped at the budget (R9)." : null;
      say(stop || "Run finished: " + (t.read || 0) + " emails read, " + (t.effects || 0) + " changes, " + (t.checks_failed || 0) + " failed checks.", stop ? "stopped" : "idle");
      for (const x of s.mails.values()) x.tr.classList.remove("live");
      break;
    }
  }
  totals();
}

function latched(on) {
  const b = $("kill");
  b.disabled = on;
  b.textContent = on ? "Agent stopped" : "Stop the agent";
  $("kill-note").textContent = on
    ? "The kill latch is set. A running pass halts before its next email or send, and no new run starts. Clear it with graveyard kill --clear."
    : "";
}

$("kill").addEventListener("click", async () => {
  $("kill").disabled = true;
  try {
    const r = await fetch("/kill", { method: "POST" });
    if (!r.ok) throw new Error(await r.text());
    latched(true);
  } catch (e) {
    $("kill").disabled = false;
    $("kill-note").textContent = "The latch was not set: " + e.message + ". Run graveyard kill in a terminal.";
  }
});

reset(null);
const es = new EventSource("/events");
es.addEventListener("run", (e) => reset(JSON.parse(e.data)));
es.addEventListener("latch", (e) => latched(e.data === "true"));
es.onmessage = (e) => {
  try {
    onEvent(JSON.parse(e.data));
  } catch (err) {
    call("?", "A trace line could not be read", String(err));
  }
};
es.onerror = () => {
  $("run").textContent = "Lost the connection to graveyard watch. Retrying.";
};
setInterval(() => s && !s.finished && s.start && totals(), 1000);
