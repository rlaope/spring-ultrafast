#!/usr/bin/env python3
"""Turns a bench/results/<stem>.json written by bench/harness.py into <stem>.md (summary) and
<stem>-*.svg (bar charts) next to it. Python 3 stdlib only; every number comes from the JSON.

For every metric and target: the value of each repeat, the median of the repeats, and the
spread = (max - min) / median of the repeats. Spread above SPREAD_FLAG_PCT is flagged.

usage: report.py bench/results/<stem>.json
"""

import json
import os
import statistics
import sys
from html import escape

SPREAD_FLAG_PCT = 5.0
LABELS = {"jvm": "Spring Boot JVM", "vt": "Spring Boot JVM + virtual threads",
          "native": "Spring Boot GraalVM native", "ultrafast": "spring-ultrafast hand port",
          "dropin": "spring-ultrafast Maven drop-in", "starter": "Spring Boot JVM + Ultrafast starter"}
SHORT = {"jvm": "JVM", "vt": "JVM + VT", "native": "GraalVM native", "ultrafast": "Hand port",
         "dropin": "Drop-in", "starter": "Starter"}
COLORS = {"jvm": "#6db33f", "vt": "#3d7a1f", "native": "#e8a33d", "ultrafast": "#b7410e",
          "dropin": "#7939a1", "starter": "#387bc4"}


def get(d, path):
    for k in path:
        if not isinstance(d, dict) or k not in d or d[k] is None:
            return None
        d = d[k]
    return d


def metrics(doc):
    """(key, title, unit, json path inside a run result, better)."""
    out = [("startup_ms", "Startup to first HTTP 200 (hyperfine median)", "ms", ("startup", "median_ms"), "lower"),
           ("rss_idle_mb", "RSS idle (after startup)", "MB", ("rss_idle_kb",), "lower"),
           ("rss_warm_mb", "RSS after warm-up", "MB", ("rss_after_warmup_kb",), "lower"),
           ("rss_after_load_mb", "RSS after load", "MB", ("rss_after_load_kb",), "lower")]
    for e in doc["config"]["endpoints"]:
        n = e["name"]
        for mode, label in (("max", "max-rate"), ("fixed", f"fixed {doc['config']['fixed_rps']} req/s")):
            out.append((f"{n}_{mode}_rps", f"{e['desc']}: {label} throughput", "req/s",
                        ("load", n, mode, "rps"), "higher"))
            for key, percentile in (("p50", "p50"), ("p90", "p90"), ("p99", "p99"),
                                    ("p999", "p99.9"), ("max", "max latency")):
                out.append((f"{n}_{mode}_{key}", f"{e['desc']}: {label} {percentile}", "ms",
                            ("load", n, mode, f"{key}_ms"), "lower"))
    return out


def series(doc, target, path, unit):
    vals = []
    for run in doc["runs"]:
        result = run["results"].get(target, {})
        v = None if "error" in result else get(result, path)
        if v is not None:
            vals.append(v / 1024.0 if unit == "MB" else float(v))
    return vals


def stats(vals):
    if not vals:
        return None
    med = statistics.median(vals)
    delta = max(vals) - min(vals)
    spread = delta / med * 100 if med else (float("inf") if delta else 0.0)
    return {"values": vals, "median": med, "spread_pct": spread, "flag": len(vals) > 1 and spread > SPREAD_FLAG_PCT}


def fmt(v, unit):
    if v is None:
        return "n/a"
    if unit == "req/s":
        return f"{v:,.0f}"
    if unit == "MB":
        return f"{v:,.1f}"
    if unit == "ms":
        return f"{v:,.0f}" if v >= 100 else f"{v:.2f}"
    return f"{v:,.2f}"


def bar_chart(path, title, unit, rows, better):
    """rows: [(target, median, spread_flag)]. Horizontal bars, one per target."""
    rows = [r for r in rows if r[1] is not None]
    w, left, bar_h, gap, top = 820, 230, 26, 12, 52
    h = top + len(rows) * (bar_h + gap) + 30
    vmax = max((r[1] for r in rows), default=1) or 1
    span = w - left - 170
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
           f'font-family="-apple-system,Segoe UI,Helvetica,Arial,sans-serif" font-size="13">',
           f'<rect width="{w}" height="{h}" fill="#ffffff"/>',
           f'<text x="16" y="24" font-size="15" font-weight="600" fill="#222">{escape(title)}</text>',
           f'<text x="16" y="42" fill="#666">{escape(unit)}, median of repeats; {better} is better</text>']
    for i, (t, v, flag) in enumerate(rows):
        y = top + i * (bar_h + gap)
        bw = max(1.0, v / vmax * span)
        label = fmt(v, unit) + (" (spread>5%)" if flag else "")
        out += [f'<text x="{left - 10}" y="{y + bar_h * 0.68:.1f}" text-anchor="end" fill="#222">'
                f'{escape(SHORT.get(t, t))}</text>',
                f'<rect x="{left}" y="{y}" width="{bw:.1f}" height="{bar_h}" rx="3" fill="{COLORS.get(t, "#888")}"/>',
                f'<text x="{left + bw + 6:.1f}" y="{y + bar_h * 0.68:.1f}" fill="#222">{escape(label)}</text>']
    out.append("</svg>")
    with open(path, "w") as f:
        f.write("\n".join(out) + "\n")


def main():
    src = sys.argv[1]
    doc = json.load(open(src))
    stem = os.path.splitext(src)[0]
    base = os.path.basename(stem)
    targets = doc["config"]["targets"]
    ran = [t for t in targets if any(t in r["results"] and "error" not in r["results"][t] for r in doc["runs"])]
    table = {}
    for key, title, unit, path, better in metrics(doc):
        table[key] = {t: stats(series(doc, t, path, unit)) for t in ran}

    h, tools, cfg = doc["host"], doc["tools"], doc["config"]
    md = [f"# PetClinic benchmark — {doc['started'][:10]}", "",
          f"Generated by `bench/report.py` from [`{base}.json`]({base}.json). Do not edit by hand.", "",
          "## Setup", "",
          f"- Host: {h['cpu']}, {h['ncpu']} cores, {h['memsize_bytes'] / 2**30:.0f} GiB RAM, {h['os']}",
          f"- Rust: `{tools['rustc']}`, {tools['rust_profile']['profile']}",
          f"- JVM: `{tools['java'].splitlines()[0] if tools['java'] else 'n/a'}`, flags: {tools['jvm_flags']}",
          f"- GraalVM: `{(tools.get('graalvm') or 'n/a').splitlines()[0]}`",
          f"- PostgreSQL {tools['postgres_server']} (local), pool size {cfg['pool_size']} on every target",
          f"- Client: {tools['oha']} on the same machine, {cfg['connections']} connections; "
          f"{cfg['duration_s']} s per run; fixed rate {cfg['fixed_rps']} req/s with latency correction",
          f"- JVM warm-up: {cfg['warmup_s_per_endpoint']} s of max-rate load per endpoint before measuring "
          f"(applied to every target)",
          f"- Startup: {tools['hyperfine']}, {cfg['startup_runs']} runs (+1 warm-up run) per repeat, "
          f"process start to first HTTP 200 on `{cfg['startup_url']}`",
          f"- Repeats: {len(doc['runs'])} (target order rotates each repeat); spread = (max - min) / median "
          f"across repeats, flagged when > {SPREAD_FLAG_PCT:.0f}%",
          f"- Commits: spring-ultrafast `{doc['sources']['repo_commit'][:10]}`, spring-petclinic "
          f"`{doc['sources']['petclinic_ref_commit'][:10]}`", ""]
    if doc.get("notes"):
        md += ["## Read this before quoting a number", ""] + [f"- {n}" for n in doc["notes"]]
        noisy = sum(1 for r in doc["runs"] for res in r["results"].values()
                    for q in ("quiet_before_startup", "quiet_before_load") if res.get(q) and not res[q]["quiet"])
        total = sum(1 for r in doc["runs"] for res in r["results"].values()
                    for q in ("quiet_before_startup", "quiet_before_load") if res.get(q))
        md += [f"- Host noise: {noisy} of {total} pre-measurement quiet checks failed "
               "(details under Errors and noise)."]
        md += [f"- Metadata fix: {m}" for m in doc.get("metadata_fixes", [])] + [""]

    md += ["## Targets", "", "| target | artifact | size | status |", "|---|---|---:|---|"]
    for t in targets:
        info = doc["targets"][t]
        art = info.get("artifact", {})
        size = f"{art['bytes'] / 1e6:.1f} MB" if art.get("bytes") else "n/a"
        expected = cfg["repeats"]
        measured = sum(t in r["results"] and "error" not in r["results"][t] for r in doc["runs"])
        status = info.get("blocked") or f"{measured}/{expected} repeats measured"
        errors = [f"repeat {r['repeat']}: {r['results'][t]['error']}" for r in doc["runs"]
                  if "error" in r["results"].get(t, {})]
        if errors:
            status += "; " + "; ".join(errors)
        md.append(f"| {LABELS[t]} | {art.get('kind', '')} | {size} | {escape(status[:400]).replace('|', '&#124;')} |")
    dropin = doc["targets"].get("dropin", {}).get("artifact", {})
    if dropin.get("sha256"):
        md.append(f"\nDrop-in binary: SHA-256 `{dropin['sha256']}`; built from spring-ultrafast `{dropin['repo_commit']}`.")
    if "ultrafast" in doc["targets"] and doc["targets"]["ultrafast"].get("artifact", {}).get("static_dir_bytes"):
        a = doc["targets"]["ultrafast"]["artifact"]
        md.append(f"\nspring-ultrafast also serves `static/` from disk ({a['static_dir_bytes'] / 1e6:.1f} MB); "
                  "the jar and the native image embed their static files.")
    md.append("")

    flagged = []
    md += ["## Results (median of repeats)", ""]
    md += ["| metric | " + " | ".join(SHORT[t] for t in ran) + " |", "|---|" + "---:|" * len(ran)]
    for key, title, unit, _, better in metrics(doc):
        cells = []
        for t in ran:
            s = table[key][t]
            if not s:
                cells.append("n/a")
                continue
            cell = fmt(s["median"], unit)
            if s["flag"]:
                cell += f" ⚠ {s['spread_pct']:.0f}%"
                flagged.append((title, t, s))
            if len(s["values"]) != cfg["repeats"]:
                cell += f" ({len(s['values'])}/{cfg['repeats']} repeats)"
            cells.append(cell)
        md.append(f"| {title} ({unit}, {better} is better) | " + " | ".join(cells) + " |")
    md.append("")
    md += ["## Spread flags", ""]
    if flagged:
        md.append(f"{len(flagged)} metric/target pairs vary by more than {SPREAD_FLAG_PCT:.0f}% across repeats "
                  "(marked ⚠ above). Per-repeat values:")
        md.append("")
        for title, t, s in flagged:
            vals = ", ".join(f"{v:.4g}" for v in s["values"])
            md.append(f"- {title} — {SHORT[t]}: {vals} (spread {s['spread_pct']:.1f}%)")
    elif not ran:
        md.append("No completed measurements; spread cannot be estimated.")
    elif not any(s and len(s["values"]) > 1 for by_target in table.values() for s in by_target.values()):
        md.append("No metric has at least two measurements; spread cannot be estimated.")
    else:
        md.append(f"No comparable metric varies by more than {SPREAD_FLAG_PCT:.0f}% across repeats.")
    md.append("")

    md += ["## Per-repeat values", "", "| metric | target | " +
           " | ".join(f"repeat {r['repeat']}" for r in doc["runs"]) + " | spread |",
           "|---|---|" + "---:|" * (len(doc["runs"]) + 1)]
    for key, title, unit, path, _ in metrics(doc):
        for t in ran:
            vals = [get(r["results"].get(t, {}), path) for r in doc["runs"]]
            cells = [fmt(v / 1024.0 if (v is not None and unit == "MB") else v, unit) for v in vals]
            s = table[key][t]
            spread = f"{s['spread_pct']:.1f}%" if s else "n/a"
            md.append(f"| {title} | {SHORT[t]} | " + " | ".join(cells) + f" | {spread} |")
    md.append("")

    errs = []
    load_count = 0
    for r in doc["runs"]:
        for t, res in r["results"].items():
            for n, load in (res.get("load") or {}).items():
                for mode in ("fixed", "max"):
                    x = load[mode]
                    load_count += 1
                    non200 = {k: v for k, v in x["status"].items() if k != "200"}
                    if x["success_rate"] < 1.0 or non200 or x["errors"]:
                        errs.append(f"- repeat {r['repeat']} {SHORT[t]} {n} {mode}: success rate "
                                    f"{x['success_rate']:.4f}, non-200 {non200}, errors {x['errors']}")
            for q in ("quiet_before_startup", "quiet_before_load"):
                if res.get(q) and not res[q]["quiet"]:
                    errs.append(f"- repeat {r['repeat']} {SHORT[t]} {q}: host not quiet after "
                                f"{res[q]['waited_s']} s: load average {res[q]['loadavg']}, "
                                f"{res[q].get('rustc_processes', 0)} rustc processes, other java/petclinic/oha "
                                f"processes: {res[q]['foreign'] or 'none'}")
    md += ["## Errors and noise", ""]
    if errs:
        md += errs
    elif load_count:
        md.append(f"All {load_count} recorded load runs returned only HTTP 200 with no client errors; "
                  "no pre-measurement quiet checks reported noise.")
    else:
        md.append("No load runs were recorded.")
    md.append("")

    charts = [("startup", "startup_ms"), ("rss-idle", "rss_idle_mb"), ("rss-after-load", "rss_after_load_mb")]
    charts += [(f"{e['name'].replace('_', '-')}-max-rps", f"{e['name']}_max_rps") for e in cfg["endpoints"]]
    charts += [(f"{e['name'].replace('_', '-')}-fixed-p99", f"{e['name']}_fixed_p99") for e in cfg["endpoints"]]
    md += ["## Charts", ""]
    mdefs = {k: (title, unit, better) for k, title, unit, _, better in metrics(doc)}
    for slug, key in charts:
        title, unit, better = mdefs[key]
        name = f"{base}-{slug}.svg"
        bar_chart(os.path.join(os.path.dirname(src), name), title, unit,
                  [(t, (table[key][t] or {}).get("median"), (table[key][t] or {}).get("flag")) for t in ran], better)
        md.append(f"![{title}]({name})")
        md.append("")
    sizes = [(t, (doc["targets"][t].get("artifact") or {}).get("bytes")) for t in targets if t != "vt"]
    name = f"{base}-artifact-size.svg"
    bar_chart(os.path.join(os.path.dirname(src), name), "Deployable artifact size", "MB",
              [(t, b / 1e6 if b else None, False) for t, b in sizes], "lower")
    md.append(f"![Deployable artifact size]({name})")
    md.append("")
    with open(stem + ".md", "w") as f:
        f.write("\n".join(md))
    print(f"wrote {stem}.md and {len(charts) + 1} charts")


if __name__ == "__main__":
    main()
