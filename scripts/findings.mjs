#!/usr/bin/env node
// Converts the output of a security scanner into Yontrack's neutral findings report, the one
// format `yontrack validate ... findings --format findings` reads without a licence feature
// (`sarif` and `trivy` need one). See docs/decisions.md.
//
//   node scripts/findings.mjs codeql-alerts ALERTS.json  > report.json   # code scanning alerts API
//   node scripts/findings.mjs gitleaks REPORT.json       > report.json   # gitleaks --report-format json
//   node scripts/findings.mjs cargo-deny OUTPUT.jsonl    > report.json   # cargo deny --format json check (stderr)
//   node scripts/findings.mjs npm-audit A.json [B.json]                  # prints chml flags, not a report
//
// The neutral report is {scanner, kind, findings: [{externalId, location, severity, title,
// rawSeverity?, url?}]}, with severity one of CRITICAL, HIGH, MEDIUM, LOW, UNKNOWN. Yontrack's
// parser rejects unknown fields, so nothing else is written. No dependencies.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const LEVELS = ['CRITICAL', 'HIGH', 'MEDIUM', 'LOW'];

function finding({ externalId, location, severity, title, rawSeverity, url }) {
  const f = { externalId: String(externalId), location: String(location), severity, title: String(title) };
  if (rawSeverity !== undefined && rawSeverity !== null && rawSeverity !== '') f.rawSeverity = String(rawSeverity);
  if (url) f.url = String(url);
  return f;
}

/**
 * Open code scanning alerts, as `gh api repos/O/R/code-scanning/alerts?state=open` lists them.
 * These are what the `codeql gate` job fails on: every language, including a Rust analysis that
 * the current run skipped because the Rust tree had not changed.
 */
export function fromCodeqlAlerts(alerts) {
  return {
    scanner: 'codeql',
    kind: 'CODE',
    findings: alerts
      .filter((a) => (a.state ?? 'open') === 'open')
      .map((a) => {
        const sec = (a.rule?.security_severity_level ?? '').toUpperCase();
        // Quality rules carry no security severity, only error/warning/note.
        const quality = { error: 'MEDIUM', warning: 'LOW', note: 'LOW' }[a.rule?.severity] ?? 'UNKNOWN';
        const where = a.most_recent_instance?.location ?? {};
        return finding({
          externalId: `${a.rule?.id ?? 'unknown'}#${a.number}`,
          location: where.path ? `${where.path}:${where.start_line ?? 0}` : 'unknown',
          severity: LEVELS.includes(sec) ? sec : quality,
          title: a.rule?.description || a.rule?.id || 'CodeQL alert',
          rawSeverity: a.rule?.security_severity_level ?? a.rule?.severity,
          url: a.html_url,
        });
      }),
  };
}

/** A gitleaks JSON report. Every leaked secret is HIGH, whatever its rule. */
export function fromGitleaks(leaks) {
  return {
    scanner: 'gitleaks',
    kind: 'SECRETS',
    findings: leaks.map((l) =>
      finding({
        externalId: l.Fingerprint || `${l.RuleID}:${l.File}:${l.StartLine}:${l.Commit}`,
        location: `${l.File}:${l.StartLine}`,
        severity: 'HIGH',
        title: l.Description || l.RuleID || 'secret',
        rawSeverity: l.RuleID,
      }),
    ),
  };
}

/**
 * cargo-deny's JSON lines. Only diagnostics of severity `error` are findings: they are what fails
 * `cargo deny check`. Warnings (duplicate versions, unused licence allowances) are not security
 * findings, and an ignored advisory comes out as a note.
 */
export function fromCargoDeny(text) {
  const findings = [];
  for (const line of text.split('\n')) {
    if (!line.trim().startsWith('{')) continue;
    let d;
    try {
      d = JSON.parse(line);
    } catch {
      continue;
    }
    const f = d.fields ?? {};
    if (d.type !== 'diagnostic' || f.severity !== 'error') continue;
    const krate = f.graphs?.[0]?.Krate;
    const where = krate ? `${krate.name}@${krate.version}` : (f.labels?.[0]?.span ?? 'Cargo.lock');
    const advisory = f.advisory;
    findings.push(
      finding({
        externalId: advisory?.id ? `${advisory.id}:${where}` : `${f.code ?? 'cargo-deny'}:${where}`,
        location: where,
        severity: 'HIGH',
        title: advisory?.title || f.message || f.code || 'cargo-deny error',
        rawSeverity: f.code,
        url: advisory?.url,
      }),
    );
  }
  return { scanner: 'cargo-deny', kind: 'DEPENDENCIES', findings };
}

/** `npm audit --json` of one or more trees, summed into the chml counts. Info counts as low. */
export function chmlFromNpmAudit(reports) {
  const sum = { critical: 0, high: 0, medium: 0, low: 0 };
  for (const r of reports) {
    const v = r.metadata?.vulnerabilities ?? {};
    sum.critical += v.critical ?? 0;
    sum.high += v.high ?? 0;
    sum.medium += v.moderate ?? 0;
    sum.low += (v.low ?? 0) + (v.info ?? 0);
  }
  return sum;
}

function main(argv) {
  const [kind, ...files] = argv;
  const json = (f) => JSON.parse(readFileSync(f, 'utf8'));
  switch (kind) {
    case 'codeql-alerts':
      return JSON.stringify(fromCodeqlAlerts(json(files[0])));
    case 'gitleaks':
      return JSON.stringify(fromGitleaks(json(files[0])));
    case 'cargo-deny':
      return JSON.stringify(fromCargoDeny(readFileSync(files[0], 'utf8')));
    case 'npm-audit': {
      const c = chmlFromNpmAudit(files.map(json));
      return `--critical ${c.critical} --high ${c.high} --medium ${c.medium} --low ${c.low}`;
    }
    default:
      throw new Error('usage: findings.mjs codeql-alerts|gitleaks|cargo-deny|npm-audit FILE...');
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    process.stdout.write(main(process.argv.slice(2)) + '\n');
  } catch (e) {
    console.error(`findings: ${e.message}`);
    process.exit(2);
  }
}
