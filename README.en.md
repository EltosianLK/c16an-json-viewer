<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — view very large JSON files (Rust)

[Tiếng Việt](README.md) · **English** · [한국어](README.ko.md) · [中文](README.zh.md) · [Français](README.fr.md) · [Español](README.es.md)

A desktop app for viewing JSON files from 1 GB to 50 GB, with a command-line tool. Design:

- The file is **memory-mapped**; it is never read into RAM as a whole.
- A **one-pass structural index** stores only containers (`{}`/`[]`), 32 bytes each.
- **Lazy tree**: children are walked only when you expand a node. Large arrays/objects are split into
  nested **range groups** `[0 … 999]`, so expanding an array with tens of millions of elements is instant.
- **Virtualised scrolling**: only the visible rows are drawn.
- **Search runs in the background** and expands the tree to the match; **Find all** lists every match
  (path, line) in a table; the copied JSONPath works directly with the `get` command.
- **One executable, `c16an-json-viewer`**, for both the GUI and the command line.
- **Interface languages**: Tiếng Việt, English, 한국어, 中文, Français, Español (menu **View → Language**).

![Welcome screen](docs/gui-man-hinh-chao.png)
![Tree navigation](docs/gui-dieu-huong.png)
![Search and reveal](docs/gui-tim-kiem.png)
![Light theme](docs/gui-giao-dien-sang.png)

## Layout

| Crate | Role |
|---|---|
| `crates/jv-core` | All logic, no GUI dependency: `source` (mmap, BOM), `scan`, `index` (StructuralIndex), `navigator` (child walking + checkpoints), `tree` (TreeModel, range groups, reveal), `path` (JSONPath), `preview`, `search`, `i18n` (translations). |
| `crates/jv-gui` | Binary `c16an-json-viewer`: no command → GUI; `index`/`get`/`gen`… → command line. Thin UI layer (eframe/egui): `job` (background threads), `document`, `app` (state), `command` (commands shared by menus/shortcuts/buttons), `theme` (c16an light/dark colours), `view` (layout, tree, details), `chrome` (menus, welcome screen, shortcuts window), `settings` (saved language). |
| `crates/jv-cli` | Library with the `index`, `get`, `gen`… commands (shared) and a separate `jv-cli` binary for development/scripts. |

Design decisions are recorded in [`DECISIONS.md`](DECISIONS.md); performance measurements in
[`BENCHMARK.md`](BENCHMARK.md) (both in Vietnamese).

## Download

Prebuilt Windows 64-bit builds are on the repo's **Releases** page (no installation needed):
`c16an-JSON-Viewer-…-win64.zip` contains a single standalone `c16an-json-viewer.exe`. Unzip and run it;
the guide, licences, icon and fonts are all embedded in the exe (menu **Help**).

## Build

Requires Rust ≥ 1.95 (the minimum egui 0.38 needs; tested with 1.97).

```bash
cargo build --release
# main binary: target/release/c16an-json-viewer (GUI + command line)
# plus target/release/jv-cli (command line only)
```

**Windows:** build directly with `cargo build --release` on Windows, or cross-compile from Linux:

```bash
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

`c16an-json-viewer.exe` only needs DLLs that ship with Windows 10/11; the GUI uses DirectX 12 or
Vulkan. It is a console application so that command-line mode can print output, support `>`
redirection and return proper exit codes. When you double-click it to open the GUI, the console window
Windows creates is closed immediately (it may flash briefly).

**Linux:** the GUI uses the wgpu renderer, so it needs `libxkbcommon-x11` and a Vulkan or OpenGL driver
at runtime. On Debian/Ubuntu, for example: `sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers`.
The file dialog (rfd) uses xdg-desktop-portal, falling back to `zenity`. Without either you can still open
files by drag-and-drop or by passing a path on the command line.

Quality checks:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # unit + proptest + headless GUI tests
cargo test --release -- --ignored --nocapture   # heavy tests: sparse file > 4 GB, 50-million-element array
```

## Using the GUI

```bash
c16an-json-viewer [file.json]
```

Open a file with the **Open file…** button on the welcome screen, **File → Open file…**, `Ctrl+O`, or by
dragging it onto the window ("Drop the file to open it" appears while dragging). During indexing a
progress bar shows %, MB/s and a cancel button; the window stays responsive. Opening another file while
one is being indexed cancels the old job.

### Language

The interface is available in **Tiếng Việt, English, 한국어, 中文, Français and Español**. Choose it in **View → Language**
or in the drop-down on the welcome screen. The choice takes effect immediately and is remembered
(`%APPDATA%\c16an-json-viewer\settings.txt` on Windows, `~/.config/c16an-json-viewer/settings.txt`
on Linux). Thousands are separated with `.` in Vietnamese and Spanish, a space in French and `,` in the other
languages. Chinese and
Korean text uses an embedded subset of Noto Sans CJK, so no fonts need to be installed.

The command line (`check`, `find`, `csv`…) always prints messages in Vietnamese.

| Key | Action |
|---|---|
| `↑` / `↓` | Select the row above / below |
| `→` / `Enter` | Expand the node (if expanded, jump to its first child) |
| `←` | Collapse the node (if collapsed, jump to its parent) |
| `PageUp` / `PageDown` | Move 20 rows |
| `Home` / `End` | First / last row |
| `Ctrl+O` | Open file |
| `Ctrl+F` | Focus the search box (`Enter` to search) |
| `F3` | Find next; wraps around at the end of the file |
| `Ctrl+Shift+F` | Find all: list every match in a table below the tree |
| `Alt+C` | Toggle match case (button **Aa**) |
| `Alt+D` | Toggle ignore accents (button **Ignore accents**) |
| `F3` / `Shift+F3` (Find all table open) | Next / previous result in the table |
| `Ctrl+T` | View the selected array as a table / back to the tree |
| `Ctrl+C` | Copy the JSONPath of the selected node |
| `F7` | Validate JSON structure (reports error line and column) |
| `F2` | Edit the selected node's value |
| `Insert` / `Delete` | Insert an element after / delete the selected node |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save as… |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | Zoom in / zoom out / default size |
| Mouse click | Select a row (click anywhere on it); click the arrow or double-click to expand/collapse |

Menu bar:
- **File**: Open file…, Save, Save as…, Exit.
- **Edit**: Undo, Redo, Edit value…, Rename key…, Insert element after…, Append element…, Delete,
  Find…, Find next, Find all, Match case, Ignore accents, Copy path, Copy value.
- **View**: View as table / Back to tree (`Ctrl+T`), Collapse all, dark/light theme (follows the OS by
  default), zoom in/out, Language.
- **Tools**: Validate JSON structure (`F7`), Export compact…, Export pretty with 2-space, 4-space or Tab
  indentation, Export table to CSV…, Profile array fields, Compress to .zip.
- **Help**: User guide (in the interface language), Keyboard shortcuts, Licenses, buy the author a
  coffee (opens the MoMo page).

Items that are not available yet, for example before a file is opened, are greyed out.

### Search

| Typed in the search box | Finds | Example |
|---|---|---|
| `KH0001` | everything that **contains** the text (keys, strings, numbers…) | `KH0001`, `KH00012`, `"maKH0001x"` |
| `"KH0001"` (in double quotes) | only keys or values **exactly equal** to it | `"KH0001"`; not `KH00012` |
| `"300"` | numbers, strings or keys exactly equal to 300 | `300`, `"300"`; not `3000`, `-300` |
| `"true"`, `"null"` | the value `true` / `null` | |

**Case**: by default search is **case-insensitive**, including accented letters: `hà nội` matches
`HÀ NỘI`, `Hà Nội`; `đ` matches `Đ`. Click **Aa** next to the search box (or `Alt+C`) to match case; it
applies to normal search, exact search and Find all.

**Ignore accents**: click **Ignore accents** (or `Alt+D`) to ignore Vietnamese diacritics: `ha noi`
matches `Hà Nội`, `HÀ NỘI`; `da nang` matches `Đà Nẵng` (`d` matches `đ`). Works for both precomposed and
decomposed text (NFC / NFD — base letter plus separate marks, common in data copied from macOS or Word).
An accented query also works: with the option on, `Hà Nội` matches like `ha noi`. Off by default.

`F3` finds the next match and wraps to the start at the end of the file; the status bar shows the
active mode, e.g. "(exact match, match case)".

**Find all** (button next to the search box or `Ctrl+Shift+F`) opens a result table below the tree: each
row shows the line number in the file, the JSONPath and a value preview; results appear while the
search runs, and **Cancel** stops it while keeping the results found so far. Click a row (or `F3` /
`Shift+F3`) to jump to the node. Several hits inside one value count once. At most 10,000 results; beyond
that the table says there are more and asks you to narrow the query (e.g. use quotes). **Copy list**
copies the results as TSV, ready to paste into Excel. The table closes when the data is edited or
another file is opened.

The interface uses **Roboto**, JSON data uses **Roboto Mono**, plus a **Noto Sans CJK** subset for
Chinese/Korean interface text. All are embedded in the program (no dependency on installed fonts).

The right-hand panel shows the path, type and size of the selected node; for a string it also shows the
**length** of the decoded text in characters and in UTF-8 bytes (like Oracle `LENGTH` / `LENGTHB`:
`"Hà Nội"` → 6 characters · 9 bytes). Values ≤ 1 MB are
pretty-printed, keeping key order and the original spelling of numbers/strings; larger values show only
the first 64 KB raw. **Copy value** copies the raw value, up to 16 MB.

### Table view and CSV export

Select an array and click **View as table** in the details panel or press `Ctrl+T`: each element becomes
a row and the table replaces the tree.
- **Columns** are the keys of the first 1,000 elements, in order of appearance; nested objects become
  columns like `addr.city` (up to 4 levels), and sub-arrays stay in one cell (`["a","b"]`). Elements
  that are not objects go into the `(value)` column. Keys that only appear after the first 1,000
  elements get no column — the table notes this.
- Scroll with the mouse wheel, the scrollbar on the right (drag anywhere, even for arrays with tens of
  millions of elements) or `↑` `↓` `PageUp` `PageDown` `Home` `End`. Click a row to see that element in
  the details panel; **Back to tree** (`Ctrl+T`) selects that element in the tree.
- **Export CSV…** writes the whole array to a `.csv` file in the background (with progress, cancellable):
  UTF-8 with BOM so Excel opens it directly, comma-separated. Strings are written decoded, `null` and
  missing keys become empty cells, numbers are written verbatim. Excel only opens the first 1,048,575
  data rows; the file still contains everything. Note that Excel converts all-digit strings
  (`00123` → `123`) when opening a CSV directly: to keep leading zeros use **Data → From Text/CSV** and
  set that column to Text.

### Field profile

Select an array and click **Profile** (details panel, table header, or **Tools → Profile array
fields**): the **whole** array is scanned in the background (with progress, cancellable) and the result
appears in a panel below — one row per field (flattened columns as in the table):
- **Present / Missing / Null**: number of elements that have the field, lack it, or have `null`.
- **Types**: share of each value type; fields mixing several types (e.g. numbers and strings) are
  highlighted.
- **Min / Max** of numbers, **Length** (characters) min–max of strings.
- **Distinct values** and the 5 **most common** values with counts. Each field keeps at most 256
  counters (bounded RAM for arrays of any size): fields with more than 256 distinct values show
  `> 256`, and the most-common counts are lower bounds (`≈`).

**Copy table** copies it as TSV, ready to paste into Excel.

### Validation, compact and pretty export

The indexer only checks the bracket structure to open files fast, so a file with a small error such as
`[1,,2]` still opens. **Tools → Validate JSON structure** (`F7`) checks the whole file against RFC 8259:
brackets, commas, colons, quoted key names, strings (control characters, escapes, UTF-8), numbers
(`01`, `1.`, `1e` are invalid) and `true`/`false`/`null`.

On an error the **JSON structure error** window shows the message, line, column, offset and the text
around the error with a `^` under the exact spot; the tree jumps to the node containing the error
(**Go to error** jumps back). Common mistakes get specific hints: trailing commas, unquoted keys, single
quotes, `//` comments, `NaN`/`Infinity`. Files too broken to open show this window as well.

**Export compact / pretty** validates and writes the new file in one pass. The output is written to
`<name>.part` and renamed only when finished, so invalid JSON, cancelling or a full disk never leave a
half-written file. Overwriting the file that is currently open is not allowed.

### Editing and saving

Select a node in the tree and use **Edit / Rename key / Insert after / Append / Delete** in the right
panel, the **Edit** menu or the shortcuts (`F2`, `Insert`, `Delete`).

- The edit dialog validates as you type: on an error it shows line and column and **Apply** is disabled,
  so the data is always valid JSON after an edit. `Ctrl+Enter` applies, `Esc` cancels.
- String values are edited as **plain text**: type `John "A"` and the program adds the quotes and
  escapes. Untick "Plain text" to enter JSON (numbers, `true`, `null`, arrays, objects…).
- Only the edited part changes: indentation, key order and number spelling elsewhere stay the same; new
  elements copy the whitespace of their neighbours. Deleting an element removes the extra comma.
- Changes live only in RAM. The window title shows `●` while there are unsaved changes; `Ctrl+Z` /
  `Ctrl+Y` undo / redo with unlimited steps. Closing the window or opening another file with unsaved
  changes asks **Save / Don't save / Cancel**.
- **Save** (`Ctrl+S`) overwrites the open file, **Save as…** (`Ctrl+Shift+S`) writes another file. Files
  are written through a temporary file before replacing the old one, so a failure midway (full disk…)
  never damages the original. The original file's UTF-8 BOM is kept.
- After each edit the program re-indexes the data in the background, keeps expanded nodes and selects
  the edited spot: instant for small files, ~0.7 s for 256 MiB, ~2.6 s for 1 GiB.
- Values larger than 1 MB cannot be edited in the dialog (they can still be deleted).

### Compress to .zip

**Tools → Compress to .zip** compresses the open file into a `.zip` next to it with the same name and a
new extension: `Report T12.json` → `Report T12.zip` (other extensions get `.zip` appended: `a.txt` →
`a.txt.zip`). If the `.zip` already exists you are asked before it is overwritten. Unsaved changes must
be saved first.

- The archive contains the original file exactly: same name (including accented characters), same bytes
  (including BOM), same modification time. Invalid JSON can be compressed too.
- Maximum Deflate level (9), standard ZIP: opens with Windows Explorer, 7-Zip, WinRAR, `unzip`. Files of
  4 GB or more use Zip64 automatically.
- Compression runs in parallel on all CPU cores: a 1 GiB JSON file becomes ~137 MiB (13%) in ~5 s,
  about 4× faster than `zip -9` while only ~2% larger.

## Command line

The same `c16an-json-viewer` executable, with a command as the first argument. The `jv-cli` binary
accepts the same commands. Messages are printed in Vietnamese.

```bash
# Generate test data: wide = very wide array; deep = deeply nested; mixed = a mix,
# with a 100 MB string, a string nested 100,000 levels deep, and Vietnamese text
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# Index and print statistics: size, container count, time, MB/s, index RAM
c16an-json-viewer index data.json

# Strict JSON validation; on error prints line, column and the exact spot, exit code 1
c16an-json-viewer check data.json

# Compact / pretty: with -o writes a file (safely via a temp file), otherwise prints to stdout
c16an-json-viewer compact data.json -o data.min.json
c16an-json-viewer pretty data.json -o data.pretty.json            # 2-space indent
c16an-json-viewer pretty data.json --indent 4 > data.pretty.json
c16an-json-viewer pretty data.json --tab -o data.pretty.json

# Compress to .zip next to the original (data.json → data.zip), keeping the name; -o for another location
c16an-json-viewer zip data.json
c16an-json-viewer zip data.json -o D:\out\data.zip

# Find all: one TSV line per result "line<TAB>path<TAB>preview"; summary on stderr
c16an-json-viewer find data.json KH0001                  # contains the text
c16an-json-viewer find data.json '"KH0001"' --limit 100  # exact match, at most 100 results
c16an-json-viewer find -i data.json 'hà nội'             # case-insensitive
c16an-json-viewer find -i -a data.json 'ha noi'          # and ignore accents (matches "Hà Nội", NFC and NFD)

# Export an array to CSV (UTF-8 with BOM, opens directly in Excel); default data.csv next to the original
c16an-json-viewer csv data.json '$.items'
c16an-json-viewer csv data.json '$' -o D:\out\table.csv     # array at the root

# Field profile of an array: TSV table on stdout, summary on stderr
c16an-json-viewer stats data.json '$.items' > profile.tsv

# Print the raw value at a JSONPath (paths copied from the GUI work as-is)
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

Example `check` error (Vietnamese output: "invalid JSON at offset 96: numbers must not have a leading
zero"):

```text
Lỗi: JSON không hợp lệ tại offset 96: số không được có chữ số 0 thừa ở đầu
  tại dòng 4, cột 29 (offset 96)
  │     {"mã": "KH02", "số dư": 01}
  │                             ^
```

On an error the program prints the message with line, column and offset (when known) and returns a
non-zero exit code. To open the GUI with a file named like a command (e.g. a file called `get`), include
the directory: `./get`.

Path syntax: `$`, `.key` (ASCII identifier), `['any key']` (escape `\'` and `\\`), `[index]`. The GUI
always produces paths of the form `$.a['x y'][3]`.

## Performance (summary, details in `BENCHMARK.md`)

| Criterion | Result |
|---|---|
| Single-threaded indexing (warm cache), 1 GB and 5 GB, 3 shapes | 525–679 MiB/s |
| Open a 1 GB file until the root tree appears | 1.05–1.23 s |
| Expand a 50-million-element array: first / later | 646 ms / < 0.1 ms |
| Search 1 GB and reveal (checkpointing runs in the background) | 120 ms search + 0.9 s background; UI spends 54 ms |
| One frame with > 1 million visible rows | ~8 ms (debug build) |
| Strict validation (`check`), 1 GiB | 2.8–3.4 s (300–380 MiB/s) |
| Compact 1 GiB / pretty 256 MiB | 4.1 s / 1.2–1.4 s |
| `.zip` 1 GiB (Deflate 9, 4 cores) | 5.3 s, 13.4% of the original |
| Apply one edit / save, 1 GiB file | ~2.6 s / ~0.5 s |
| CSV export of 2 million objects (251 MiB) / 71.5 million elements (924 MiB) | 3.0 s / 12.6–13.8 s |
| Field profile of the same two arrays | 2.9 s / 11.8 s |

## Known limitations

- **Do not modify the file while it is open.** The file is mapped with `mmap`. If another process
  modifies or truncates it while it is being viewed, the displayed data may be wrong and the process may
  even receive `SIGBUS`. This is the only reason for `unsafe` in the code
  (`crates/jv-core/src/source.rs`, with a `// SAFETY:` comment).
- **The index does not fully check JSON grammar**, for speed. For example `{"a" 1}` still indexes.
  Structural errors such as mismatched brackets, unterminated strings or trailing data are still
  reported with an offset. Local syntax errors are reported by the Navigator when you expand the node
  containing them. Use **Tools → Validate JSON structure** (`F7`) or the `check` command for a full check.
- **Index RAM = 32 bytes × number of containers.** Container-dense JSON can need a large index, e.g.
  5 GB of `deep` data needs ~5 GB of index RAM. Arrays of only numbers or strings cost very little.
- **The first time you expand a page deep inside a large array** the whole container is walked once to
  build checkpoints, about 0.6–0.9 s for 50–70 million elements. The result is cached, so later
  expansions are instant.
- **Search** covers both keys and values. Case-insensitive matching only folds upper/lower-case pairs
  with the same UTF-8 length (enough for Vietnamese and all common Latin letters); a few rare characters
  such as `ẞ`, `İ` and the Kelvin sign `K` match only as typed. Ignore accents only applies to Vietnamese
  letters (`ä`, `ç`, `ñ` stay as they are) and to at most two separate marks per letter. Normal search
  matches raw bytes as escaped in the file (e.g. `\"`), not the decoded string. Exact search (`"…"`)
  escapes `"` and `\` in the query automatically, but a string written in the file as `\u00e9` instead
  of `é` will not match.
- **Duplicate keys in an object**: each key is shown as its own row; `get` and JSONPath take the first
  occurrence. Renaming keys and inserting elements do not check for duplicates.
- **Editing large files uses RAM**: the first edit copies all data into RAM (a 1 GB file needs ~1 GB
  extra, temporarily ~2 GB while applying a change). Each edit re-indexes everything (~2.6 s for 1 GiB).
- **Decomposed Vietnamese text (NFD)**, i.e. a letter plus separate marks (common in files made on
  macOS), may show ^, ˘ and the horn of ơ/ư in the wrong place: Roboto lacks these combining marks.
  The data is unchanged; the common precomposed form (NFC) displays correctly.
- **The CJK font is a subset** containing only the characters of the interface translations, so Chinese,
  Japanese or Korean text *inside JSON data* may show as boxes. The data itself is unchanged.
- **UTF-8 only.** Invalid UTF-8 in strings is shown lossily (`�`) without breaking viewing; the
  validation command reports it as an error.
- **Pretty-printing very deeply nested files inflates them**: each line is indented by depth, so a string
  nested 100,000 levels deep produces ~20 GB of indentation. Typical data (a few dozen levels) grows
  about 1.5×.
- **Validation is grammatical, not semantic**: very large numbers such as `1e999` are valid (no `f64`
  limit); a lone `\uD800` is grammatically valid and not reported. Compact/pretty keep the original
  spelling of numbers and strings (`1.50` stays `1.50`, `\u00e9` is not turned into `é`).
- Indexing is single-threaded without SIMD. Possible improvements: SIMD scanning and parallel indexing.

## Acceptance criteria

- [x] Open a 1 GB file and see the root tree in < 3 s (measured 1.05–1.23 s); the UI never freezes since
      indexing runs in the background.
- [x] Single-threaded indexing ≥ 500 MB/s with a warm cache (measured 525–679 MiB/s).
- [x] Expand a 50-million-element array in < 1 s the first time (646 ms), instantly afterwards.
- [x] Smooth scrolling with > 1 million visible rows (test `million_visible_rows_render_only_viewport`).
- [x] Search finds and expands to the right node (headless tests and manual checks with a 1 GB file).
- [x] Copy path produces a JSONPath usable with `get` (test `get_roundtrip` runs on every node).
- [x] All edge cases from the specification are tested and pass; Navigator ↔ serde_json proptest runs
      1,000 cases.
- [x] Validation agrees with `serde_json` on 281,769 random near-valid / broken JSON samples
      (0 differences); compact and pretty preserve values.
- [x] Clippy and fmt are clean; the README covers building, usage and known limitations.

## Development and releases

- Every push to `main` or pull request runs `cargo fmt --check`, `clippy` and `cargo test` on Linux and
  Windows with GitHub Actions (`.github/workflows/ci.yml`).
- Release: create a tag like `v0.4.0` and push it (`git tag v0.4.0 && git push origin v0.4.0`). The
  `release.yml` workflow builds the Windows version, zips the exe alone and attaches it to the
  Releases page. The quick guides live in `assets/guide/{vi,en,ko,zh}.txt` and are embedded at build time.

## Support the author

If c16an JSON Viewer helps you, buy the author a coffee ☕ via MoMo:
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** — or in the app choose
**Help → Buy the author a coffee**.

## License

MIT — see [`LICENSE`](LICENSE).

Fonts embedded in the app: Roboto and Roboto Mono (© The Roboto Project Authors) and a subset of Noto
Sans CJK SC (© Adobe), SIL Open Font License 1.1 — see
[`assets/fonts/OFL.txt`](assets/fonts/OFL.txt) and
[`assets/fonts/OFL-NotoSansCJK.txt`](assets/fonts/OFL-NotoSansCJK.txt) (the full texts are also
shown in the app: **Help → Licenses**).
