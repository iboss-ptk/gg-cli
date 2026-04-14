---
name: Google Sheets agent CLI
overview: Design `gg` as a non-interactive-first Rust CLI for game dev sheet workflows. Agents pull sheets as readable annotated TSV, run local simulations (formulas or Python), edit, and push diffs — with automatic backup snapshots before every push so you can always undo.
todos:
  - id: bootstrap-cli
    content: Add clap-based multi-command skeleton with layered --help and per-command examples.
    status: pending
  - id: oauth-desktop
    content: Implement desktop OAuth + refresh token cache; `gg auth login|status|logout`.
    status: pending
  - id: pull-command
    content: Implement `gg pull` that fetches spreadsheet into the bundle directory (one annotated TSV per tab + manifest + styles config).
    status: pending
  - id: annotated-tsv-format
    content: "Design and implement the annotated TSV format: metadata header, column types, formula annotation, semantic style tags."
    status: pending
  - id: styles-detect
    content: Implement `gg styles detect` to auto-suggest semantic style mappings from a pulled sheet, and style config in gg.toml.
    status: pending
  - id: sim-eval
    content: Implement `gg eval` for local formula evaluation and Python script bridge for simulation workflows.
    status: pending
  - id: push-and-backup
    content: Implement `gg push` with auto-snapshot before push, diff-based minimal API calls, --dry-run, --yes.
    status: pending
  - id: undo-command
    content: Implement `gg undo` that restores the sheet to the pre-push snapshot state.
    status: pending
isProject: false
---

# Google Sheets CLI (`gg`) — design plan

## Context: game dev sheets

- **Primary user:** You + coding agents. You instruct agents to read, edit, simulate, and push changes to game design spreadsheets.
- **Core pain:** Agents cannot see or reason about sheets today. You want them to read balance tables, tweak formulas, run simulations, and push — without destroying anything.
- **Sheet types:** Balance tables (damage/HP/XP curves), loot/drop tables, economy models, content databases (items, enemies, skills), production tracking. Mixed: some tabs are flat data, some are formula-heavy computed views. 10+ tabs cross-referencing each other, medium size.
- **Formatting:** Semantic — colors mean things (error, header, total). You define the mapping, not round-trip raw RGB.
- **Simulation:** Today it's too painful. You want: quick what-ifs via formula evaluation locally, and heavier sims via Python scripts that read/write the TSV files.
- **Safety:** Undo last push. You need confidence that the agent won't irreversibly break a sheet.
- **Team:** Small team (2-5), informal coordination.

## Core loop

```mermaid
flowchart LR
  pull["gg pull"] --> bundle["Local bundle\n(annotated TSV)"]
  bundle --> read["Agent reads\ntabs"]
  read --> sim["gg eval / Python\nsimulation"]
  sim --> edit["Agent edits\nTSV files"]
  edit --> dryrun["gg push --dry-run\nreview plan"]
  dryrun --> push["gg push\n(auto-snapshots\nbefore writing)"]
  push --> sheets["Google Sheets"]
  sheets --> pull
  push -.-> undo["gg undo\n(restore snapshot)"]
  undo -.-> sheets
```



## Local bundle layout

```
mysheet/
  manifest.toml                 # spreadsheet metadata + sync state
  gg.toml                       # semantic style rules
  tabs/
    Balance.tsv                 # one annotated TSV per sheet tab
    LootTable.tsv
    Economy.tsv
    ...
  .snapshots/                   # auto-created by gg push
    2026-04-14T10-30-00Z/       # timestamped pre-push snapshot
      tabs/
        Balance.tsv
        LootTable.tsv
        ...
      manifest.toml
```

`**manifest.toml**` — machine state:

```toml
spreadsheet_id = "1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgVE2upms"
spreadsheet_url = "https://docs.google.com/spreadsheets/d/1Bxi.../edit"
pulled_at = "2026-04-14T10:30:00Z"
revision_hash = "sha256:abc123..."

[[tabs]]
title = "Balance"
sheet_id = 0
file = "tabs/Balance.tsv"

[[tabs]]
title = "LootTable"
sheet_id = 789
file = "tabs/LootTable.tsv"
```

`**gg.toml**` — user-owned semantic style rules:

```toml
[styles]
error = { bg = "#ff0000" }
header = { bold = true, bg = "#4a86c8", fg = "#ffffff" }
total = { bold = true, border_top = "solid" }
warning = { bg = "#fff2cc" }
computed = { italic = true, fg = "#666666" }
nerfed = { fg = "#999999", strikethrough = true }
buffed = { fg = "#00aa00", bold = true }
```

## Annotated TSV format

Each `.tsv` file is a valid TSV with a structured `#`-prefixed header. Standard TSV tools still work on the data rows.

Example `tabs/Balance.tsv` — a damage scaling table:

```
## sheet: Balance
## sheet_id: 0
## rows: 52
## cols: 7 (A-G)
#
# [@tag] = semantic style   {=FORMULA} = formula before computed value
#
A	B	C	D	E	F	G
[@header] Level	[@header] Base ATK	[@header] Scaling	[@header] Final ATK	[@header] HP	[@header] Hits to Kill	[@header] Notes
1	10	1.0	{=B3*C3} 10	50	{=E3/D3} 5.0	
2	10	1.15	{=B4*C4} 11.5	65	{=E4/D4} 5.7	
3	10	1.32	{=B5*C5} 13.2	82	{=E5/D5} 6.2	
4	10	1.52	{=B6*C6} 15.2	100	{=E6/D6} 6.6	[@warning] too tanky?
5	10	{=C6*1.15} 1.75	{=B7*C7} 17.5	120	{=E7/D7} 6.9	
...
50	10	{=C51*1.15} 117.4	{=B52*C52} 1174	{=D52*8} 9392	{=E52/D52} 8.0	[@nerfed] was 10.0
```

**What an agent sees at a glance:**

- Column A is level, B is base ATK, C is a scaling multiplier (some hard-coded, some formula-chained), D is computed final ATK, E is HP, F is hits-to-kill ratio.
- The `[@warning]` on level 4 flags a design concern. The `[@nerfed]` on level 50 notes a past change.
- Formulas are visible inline: the agent can see that `C7 = C6 * 1.15` (geometric scaling) and reason about the curve.

**Format rules (unchanged from prior plan):**

- `##` metadata header: sheet name, dimensions, merge ranges.
- Column index row for A1 addressing.
- `[@tag]` semantic style annotations resolved from `gg.toml`.
- `{=FORMULA} value` inline where formulas exist; plain values have no prefix.
- Tab-separated; tabs/newlines in values are escaped.

## Simulation: `gg eval`

The key new capability. Two modes:

### Formula evaluation (built-in)

```
gg eval --in mysheet/ --tab Balance --cells "D3:D52"
gg eval --in mysheet/ --tab Balance --cells "F3:F52" --set "B3=15"
gg eval --in mysheet/ --tab Balance --what-if "C3=1.2,C4=1.35" --watch "F3:F10"
```

- Parses `{=FORMULA}` from the TSV, builds a dependency graph, evaluates locally.
- `--set` / `--what-if`: override input cells, recompute dependents, print results. Does NOT modify files — pure read + compute.
- `--write`: actually writes updated computed values back to the TSV (for agents that want to see the effect before pushing).
- Scope: support the Sheets formula subset that matters for game math: arithmetic, `SUM`, `AVERAGE`, `MIN`, `MAX`, `IF`, `VLOOKUP`, `INDEX`/`MATCH`, `ROUND`, basic math functions. Not aiming for full Sheets parity — if a formula is unsupported, print a clear message and fall through.

### Python bridge (for heavy sims)

```
gg export --in mysheet/ --tab Balance --format csv --out balance.csv
gg export --in mysheet/ --tab LootTable --format json --out loot.json

# Agent writes and runs a Python script that reads CSV, simulates 10k combats, writes results
python sim_damage.py --input balance.csv --output sim_results.csv

gg import --into mysheet/ --tab SimResults --from sim_results.csv --create-if-missing
```

- `gg export`: project a tab to clean CSV or JSON (no annotations, just data — ready for `pandas`).
- `gg import`: bring external data back into a tab's TSV. `--create-if-missing` adds a new tab file + manifest entry.
- The agent's workflow: export -> Python sim -> import results -> push.

## Safety: snapshots and undo

### Automatic pre-push snapshots

Every `gg push` (non-dry-run) automatically:

1. Re-pulls the current remote state.
2. Saves it to `.snapshots/<timestamp>/` (full TSV bundle copy).
3. Then applies changes.

This means you always have the exact remote state from right before your push.

### `gg undo`

```
gg undo --in mysheet/                    # restore last pre-push snapshot
gg undo --in mysheet/ --list             # show available snapshots
gg undo --in mysheet/ --snapshot 2026-04-14T10-30-00Z   # restore specific
gg undo --in mysheet/ --dry-run          # show what would be reverted
```

- Reads the snapshot, diffs against current remote, pushes the restoration.
- Same `--dry-run` flow as `push` — agent sees exactly what will revert before executing.
- Snapshots are local files; they survive even if the sheet is mangled.

### Snapshot retention

```toml
# in gg.toml
[snapshots]
keep = 10          # keep last N snapshots (default 10)
```

Old snapshots are pruned on each push.

## Commands (complete list)


| Command                         | Purpose                                            |
| ------------------------------- | -------------------------------------------------- |
| `gg auth login|logout|status`   | OAuth credential management                        |
| `gg pull`                       | Fetch sheet to local annotated TSV bundle          |
| `gg push [--dry-run] [--yes]`   | Diff and push local changes (auto-snapshots first) |
| `gg undo [--list] [--dry-run]`  | Restore a pre-push snapshot                        |
| `gg diff`                       | Show local changes vs last pull                    |
| `gg eval [--what-if] [--watch]` | Local formula evaluation and what-if               |
| `gg export --format csv|json`   | Export clean data for Python/scripts               |
| `gg import --from file`         | Import external data into a tab                    |
| `gg styles detect`              | Auto-suggest semantic style rules                  |


Every command has `--help` with Examples (per cli-for-agents).

## What is NOT in v1

- Full Sheets formula parity in `eval` (just the game-math subset).
- Charts, images, pivot tables, data validation, conditional formatting rules.
- Concurrent multi-user merge (conflict = reject + re-pull).
- Named ranges as first-class objects.
- Built-in Monte Carlo / simulation engine (use Python via export/import).

## Implementation notes

- **CLI:** `clap` derive, `after_help` examples per subcommand.
- **Google API:** `google-sheets4` + `yup-oauth2` crates.
- **TSV format:** custom parser/writer with serde support for the annotated format.
- **Formula engine:** lightweight expression evaluator (consider `evalexpr` crate or custom recursive-descent for Sheets-like syntax). Build a cell dependency DAG for recomputation order.
- **Diff engine:** cell-level (value + formula + tags). Structural diff from manifest comparison.
- **Config:** `toml` crate for `manifest.toml` and `gg.toml`.
- **Snapshots:** plain file copies into `.snapshots/`; cheap and debuggable.

## Milestone sequence

1. **CLI skeleton + OAuth** — prove wiring with `gg auth login/status`.
2. `**gg pull`** with annotated TSV — agent can read a game design sheet.
3. `**gg styles detect**` — bootstrap `gg.toml` from a real sheet.
4. `**gg eval**` — local formula evaluation + what-if. The "now agents can reason about balance" moment.
5. `**gg export` / `gg import**` — Python simulation bridge.
6. `**gg push --dry-run**` — diff engine + operation plan.
7. `**gg push` + auto-snapshot** — execute changes with safety net.
8. `**gg undo`** — restore from snapshots.
9. `**gg diff**` — convenience diff view.

