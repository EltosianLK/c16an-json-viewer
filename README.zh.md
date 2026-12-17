<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — 超大 JSON 文件查看器（Rust）

[Tiếng Việt](README.md) · [English](README.en.md) · [한국어](README.ko.md) · **中文** · [Français](README.fr.md) · [Español](README.es.md)

用于查看 1 GB 到 50 GB JSON 文件的桌面应用，并附带命令行工具。设计要点：

- 文件通过 **mmap** 映射，不会整体读入内存。
- **一次扫描的结构索引**只记录容器（`{}`/`[]`），每个容器 32 字节。
- **惰性树**：只有展开节点时才遍历子节点。大型数组/对象被拆分为多级嵌套的**区间分组** `[0 … 999]`，
  因此展开数千万元素的数组也是瞬间完成。
- **虚拟滚动**：只绘制可见的行。
- **搜索在后台线程运行**，并自动展开到匹配的节点；**查找全部**把所有结果（路径、行号）列成表格；
  复制的 JSONPath 可直接用于 `get` 命令。
- **同一个可执行文件 `c16an-json-viewer`** 同时提供图形界面和命令行。
- **界面语言**：Tiếng Việt、English、한국어、中文、Français、Español（菜单 **视图 → 语言**）。

![欢迎界面](docs/gui-man-hinh-chao.png)
![树导航](docs/gui-dieu-huong.png)
![搜索与定位](docs/gui-tim-kiem.png)
![浅色主题](docs/gui-giao-dien-sang.png)

## 结构

| Crate | 作用 |
|---|---|
| `crates/jv-core` | 全部逻辑，不依赖 GUI：`source`（mmap、BOM）、`scan`、`index`（StructuralIndex）、`navigator`（子节点遍历 + 检查点）、`tree`（TreeModel、区间分组、reveal）、`path`（JSONPath）、`preview`、`search`、`i18n`（翻译）。 |
| `crates/jv-gui` | 二进制 `c16an-json-viewer`：无命令 → 图形界面；`index`/`get`/`gen`… → 命令行。轻量 UI 层（eframe/egui）：`job`（后台线程）、`document`、`app`（状态）、`command`（菜单/快捷键/按钮共用的命令）、`theme`（c16an 浅色/深色配色）、`view`（布局、树、详情）、`chrome`（菜单、欢迎界面、快捷键窗口）、`settings`（保存的语言）。 |
| `crates/jv-cli` | `index`、`get`、`gen`… 命令库（共用）以及供开发/脚本使用的独立二进制 `jv-cli`。 |

设计决策记录在 [`DECISIONS.md`](DECISIONS.md)，性能测量记录在 [`BENCHMARK.md`](BENCHMARK.md)（均为越南语）。

## 下载

仓库的 **Releases** 页面提供预编译的 Windows 64 位版本（无需安装）：
`c16an-JSON-Viewer-…-win64.zip` 中只有一个可独立运行的 `c16an-json-viewer.exe`。解压后直接运行；使用指南、
许可证、图标和字体都已内置在 exe 中（菜单 **帮助**）。

## 构建

需要 Rust ≥ 1.95（egui 0.38 的最低要求；已用 1.97 测试）。

```bash
cargo build --release
# 主程序：target/release/c16an-json-viewer（图形界面 + 命令行）
# 另有 target/release/jv-cli（仅命令行）
```

**Windows：** 在 Windows 上直接 `cargo build --release`，或在 Linux 上交叉编译：

```bash
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

`c16an-json-viewer.exe` 只需要 Windows 10/11 自带的 DLL；图形界面使用 DirectX 12 或 Vulkan。它被构建为
控制台程序，以便命令行模式能输出结果、支持 `>` 重定向并返回正确的退出码。双击打开图形界面时，Windows
自动创建的控制台窗口会立即关闭（可能会闪一下）。

**Linux：** 图形界面使用 wgpu 渲染器，运行时需要 `libxkbcommon-x11` 和 Vulkan 或 OpenGL 驱动。例如在
Debian/Ubuntu 上：`sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers`。打开文件对话框（rfd）使用
xdg-desktop-portal，没有时使用 `zenity`。两者都没有时，仍可通过拖放或在命令行传入路径打开文件。

质量检查：

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # 单元测试 + proptest + 无头 GUI 测试
cargo test --release -- --ignored --nocapture   # 重型测试：> 4 GB 稀疏文件、5000 万元素数组
```

## 使用图形界面

```bash
c16an-json-viewer [file.json]
```

可以通过欢迎界面上的 **打开文件…** 按钮、菜单 **文件 → 打开文件…**、`Ctrl+O`，或把文件拖到窗口中打开（拖动时
显示“松开以打开文件”）。建立索引期间，进度条显示百分比、MB/s 和取消按钮，窗口保持响应。正在索引时打开
新文件，旧任务会自动取消。

### 语言

界面支持 **Tiếng Việt、English、한국어、中文、Français、Español**。在 **视图 → 语言** 菜单或欢迎界面的下拉框中选择。选择立即生效
并会被保存（Windows：`%APPDATA%\c16an-json-viewer\settings.txt`，Linux：
`~/.config/c16an-json-viewer/settings.txt`）。千位分隔符在越南语和西班牙语中为 `.`，法语中为空格，其他语言为 `,`。中文和韩文使用
内置的 Noto Sans CJK 子集字体，无需另外安装字体。

命令行（`check`、`find`、`csv`…）始终以越南语输出信息。

| 按键 | 作用 |
|---|---|
| `↑` / `↓` | 选择上一行 / 下一行 |
| `→` / `Enter` | 展开节点（已展开则跳到第一个子节点） |
| `←` | 折叠节点（已折叠则跳到父节点） |
| `PageUp` / `PageDown` | 移动 20 行 |
| `Home` / `End` | 第一行 / 最后一行 |
| `Ctrl+O` | 打开文件 |
| `Ctrl+F` | 聚焦搜索框（按 `Enter` 搜索） |
| `F3` | 查找下一个；到文件末尾后从头开始 |
| `Ctrl+Shift+F` | 查找全部：在树下方的表格中列出所有结果 |
| `Alt+C` | 开关区分大小写（按钮 **Aa**） |
| `Alt+D` | 开关忽略重音（按钮 **忽略重音**） |
| `F3` / `Shift+F3`（查找全部表格打开时） | 表格中的下一个 / 上一个结果 |
| `Ctrl+T` | 以表格查看所选数组 / 返回树视图 |
| `Ctrl+C` | 复制所选节点的 JSONPath |
| `F7` | 检查 JSON 结构（报告出错的行、列） |
| `F2` | 编辑所选节点的值 |
| `Insert` / `Delete` | 在后面插入元素 / 删除所选节点 |
| `Ctrl+Z` / `Ctrl+Y` | 撤销 / 重做 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为… |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | 放大 / 缩小 / 默认大小 |
| 鼠标点击 | 选择行（点击行内任意位置）；点击箭头或双击展开/折叠 |

菜单栏：
- **文件**：打开文件…、保存、另存为…、退出。
- **编辑**：撤销、重做、编辑值…、重命名键…、在后面插入元素…、在末尾追加元素…、删除、查找…、查找下一个、
  查找全部、区分大小写、忽略重音、复制路径、复制值。
- **视图**：以表格查看 / 返回树视图（`Ctrl+T`）、全部折叠、深色/浅色主题（默认跟随系统）、放大/缩小、语言。
- **工具**：检查 JSON 结构（`F7`）、导出紧凑格式（compact）…、以 2 空格、4 空格或 Tab 缩进导出美化格式
  （pretty）、将表格导出为 CSV…、数组字段统计、压缩为 .zip 文件。
- **帮助**：使用指南（按界面语言显示）、快捷键、许可证、请作者喝杯咖啡（打开 MoMo 页面）。

暂不可用的菜单项（例如尚未打开文件时）显示为灰色。

### 搜索

| 在搜索框中输入 | 查找内容 | 示例 |
|---|---|---|
| `KH0001` | **包含**该字符串的所有位置（键、字符串、数字…） | `KH0001`、`KH00012`、`"maKH0001x"` |
| `"KH0001"`（加双引号） | 仅**完全等于**该字符串的键或值 | `"KH0001"`；不匹配 `KH00012` |
| `"300"` | 完全等于 300 的数字、字符串或键 | `300`、`"300"`；不匹配 `3000`、`-300` |
| `"true"`、`"null"` | 值 `true` / `null` | |

**大小写**：默认**不区分**，带重音的字母同样适用：`hà nội` 匹配 `HÀ NỘI`、`Hà Nội`；`đ` 匹配 `Đ`。点击搜索框旁的
**Aa** 按钮（或 `Alt+C`）开启区分大小写；对普通搜索、精确搜索和查找全部都有效。

**忽略重音**：点击 **忽略重音** 按钮（或 `Alt+D`）后不区分越南语声调符号：`ha noi` 匹配 `Hà Nội`、`HÀ NỘI`；
`da nang` 匹配 `Đà Nẵng`（`d` 匹配 `đ`）。预组合字符和分解字符（NFC / NFD——基本字母加独立符号，常见于从
macOS 或 Word 复制的数据）都支持。输入带重音的查询也可以：开启后 `Hà Nội` 与 `ha noi` 的匹配效果相同。
默认关闭。

`F3` 查找下一个结果，到文件末尾后从头开始；状态栏显示当前模式，例如“(完全匹配, 区分大小写)”。

**查找全部**（搜索框旁的按钮或 `Ctrl+Shift+F`）在树下方打开结果表：每行显示文件中的行号、JSONPath 和值预览；
搜索过程中结果逐步出现，点击 **取消** 可停止并保留已找到的结果。点击某行（或 `F3` / `Shift+F3`）跳转到该节点。
同一个值内的多处匹配只计一次。最多 10,000 个结果；超过时表格会提示还有更多，请缩小搜索范围（例如使用双引号）。
**复制列表** 以 TSV 格式复制，可直接粘贴到 Excel。编辑数据或打开其他文件时表格自动关闭。

界面使用 **Roboto** 字体，JSON 数据使用 **Roboto Mono**，中文/韩文界面文字使用 **Noto Sans CJK** 子集。
全部内置在程序中（不依赖系统已安装的字体）。

右侧面板显示所选节点的路径、类型和大小；如果是字符串，还会显示解码后文本的**长度**（字符数和 UTF-8 字节数，
相当于 Oracle 的 `LENGTH` / `LENGTHB`：`"Hà Nội"` → 6 个字符 · 9 字节）。≤ 1 MB 的值会美化显示，保留键的顺序以及数字/字符串的原始写法；
更大的值只显示前 64 KB 原始内容。**复制值** 复制原始值，最多 16 MB。

### 表格视图与导出 CSV

选择一个数组，在详情面板点击 **以表格查看** 或按 `Ctrl+T`：每个元素成为一行，表格取代树视图。
- **列** 为前 1,000 个元素的键，按出现顺序排列；嵌套对象展开为 `addr.city` 这样的列（最多 4 级），子数组整体
  放在一个单元格中（`["a","b"]`）。不是对象的元素放在 `(值)` 列。只在前 1,000 个元素之后出现的键没有对应的列——
  表格会注明这一点。
- 可用鼠标滚轮、右侧滚动条（可拖到任意位置，即使数组有数千万个元素）或 `↑` `↓` `PageUp` `PageDown` `Home`
  `End` 滚动。点击某行在详情面板中查看该元素；**返回树视图**（`Ctrl+T`）后树中已选中该元素。
- **导出 CSV…** 在后台把整个数组写入 `.csv` 文件（显示进度，可取消）：带 BOM 的 UTF-8，Excel 可直接打开，
  逗号分隔。字符串写入解码后的内容，`null` 和缺失的键为空单元格，数字按原样写入。Excel 只能打开前
  1,048,575 行数据；文件仍包含全部内容。注意 Excel 直接打开 CSV 时会转换纯数字字符串（`00123` → `123`）：
  要保留前导零，请使用 **数据 → 从文本/CSV** 并把该列设为文本。

### 字段统计

选择一个数组并点击 **统计**（详情面板、表头，或 **工具 → 数组字段统计**）：在后台扫描**整个**数组（显示进度，
可取消），结果显示在下方面板中——每个字段（与表格相同的展平列）一行：
- **存在 / 缺失 / Null**：拥有该字段、缺少该字段、值为 `null` 的元素数量。
- **类型**：各种值类型的比例；混合多种类型的字段（例如数字与字符串混合）会高亮显示。
- 数字的 **最小值 / 最大值**，字符串 **长度**（字符数）的最小–最大值。
- **不同值数量** 以及最**常见值**前 5 个及其次数。每个字段最多保留 256 个计数器（无论数组多大，内存都有上限）：
  不同值超过 256 个的字段显示 `> 256`，常见值的次数为下限（`≈`）。

**复制表格** 以 TSV 格式复制，可直接粘贴到 Excel。

### 结构检查、紧凑格式与美化格式

为了快速打开文件，索引器只检查括号结构，因此含有 `[1,,2]` 这类小错误的文件仍能打开。**工具 → 检查 JSON 结构**
（`F7`）按照 RFC 8259 检查整个文件：括号、逗号、冒号、键名必须加双引号、字符串（控制字符、转义、UTF-8）、
数字（`01`、`1.`、`1e` 均错误）以及 `true`/`false`/`null`。

发现错误时，**JSON 结构错误** 窗口显示错误信息、行、列、偏移量以及错误附近的文本，并用 `^` 指出确切位置；
树会跳转到包含错误的节点（**转到错误位置** 按钮可再次跳转）。常见错误有专门提示：多余的逗号、键没有双引号、
单引号、`//` 注释、`NaN`/`Infinity`。损坏到无法打开的文件也会显示此窗口。

**导出紧凑 / 美化格式** 在一次扫描中完成检查并写入新文件。输出先写入 `<名称>.part`，完成后才重命名，因此即使
JSON 有误、被取消或磁盘已满，也不会留下写了一半的文件。不允许覆盖当前打开的文件。

### 编辑与保存

在树中选择一个节点，然后使用右侧面板中的 **编辑 / 重命名键 / 在后面插入 / 追加 / 删除** 按钮、**编辑** 菜单或
快捷键（`F2`、`Insert`、`Delete`）。

- 编辑对话框在输入时即时检查：有错误时显示行和列，并禁用 **应用** 按钮，因此编辑后的数据始终是合法 JSON。
  `Ctrl+Enter` 应用，`Esc` 取消。
- 字符串值以**纯文本**编辑：输入 `John "A"`，程序会自动加上双引号并转义。取消勾选“纯文本”即可输入 JSON
  （数字、`true`、`null`、数组、对象…）。
- 只有编辑的部分会改变：其余部分的缩进、键顺序、数字写法保持不变；新元素沿用相邻元素的空白格式。删除元素时
  会自动去掉多余的逗号。
- 修改只保存在内存中。有未保存的修改时，窗口标题显示 `●`；`Ctrl+Z` / `Ctrl+Y` 撤销 / 重做，步数不限。
  有未保存修改时关闭窗口或打开其他文件，程序会询问 **保存 / 不保存 / 取消**。
- **保存**（`Ctrl+S`）覆盖当前文件，**另存为…**（`Ctrl+Shift+S`）写入其他文件。文件先写入临时文件再替换旧文件，
  因此中途出错（磁盘已满…）也不会损坏原文件。原文件的 UTF-8 BOM 会被保留。
- 每次编辑后，程序在后台重新索引全部数据，保留已展开的节点并选中刚编辑的位置：小文件瞬间完成，256 MiB 约
  0.7 秒，1 GiB 约 2.6 秒。
- 大于 1 MB 的值无法在对话框中直接编辑（仍可删除）。

### 压缩为 .zip 文件

**工具 → 压缩为 .zip 文件** 把当前文件压缩为同目录下同名、扩展名改为 `.zip` 的文件：
`Report T12.json` → `Report T12.zip`（其他扩展名则追加 `.zip`：`a.txt` → `a.txt.zip`）。如果 `.zip` 文件已存在，
覆盖前会先询问。有未保存的修改时需要先保存。

- 压缩包内是原文件本身：文件名保持不变（包括带重音的字符），每个字节保持不变（包括 BOM），修改时间保持不变。
  结构错误的 JSON 文件同样可以压缩。
- 最高 Deflate 级别（9），标准 ZIP 格式：可用 Windows 资源管理器、7-Zip、WinRAR、`unzip` 解压。4 GB 及以上的文件
  自动使用 Zip64。
- 在所有 CPU 核心上并行压缩：1 GiB 的 JSON 文件约 5 秒压缩到约 137 MiB（13%），比 `zip -9` 快约 4 倍，体积只大约 2%。

## 使用命令行

同一个 `c16an-json-viewer` 文件，在第一个参数处加上命令即可。`jv-cli` 二进制接受相同的命令。信息以越南语输出。

```bash
# 生成测试数据：wide = 非常宽的数组；deep = 深度嵌套；mixed = 混合，
# 含 100 MB 字符串、嵌套 100,000 层的字符串以及越南语文本
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# 建立索引并输出统计：大小、容器数量、耗时、MB/s、索引内存
c16an-json-viewer index data.json

# 严格的 JSON 结构检查；出错时输出行、列和确切位置，退出码 1
c16an-json-viewer check data.json

# 紧凑 / 美化：带 -o 则写入文件（通过临时文件，安全），否则输出到 stdout
c16an-json-viewer compact data.json -o data.min.json
c16an-json-viewer pretty data.json -o data.pretty.json            # 2 空格缩进
c16an-json-viewer pretty data.json --indent 4 > data.pretty.json
c16an-json-viewer pretty data.json --tab -o data.pretty.json

# 在原文件旁压缩为 .zip（data.json → data.zip），保留文件名；用 -o 指定其他位置
c16an-json-viewer zip data.json
c16an-json-viewer zip data.json -o D:\out\data.zip

# 查找全部：每个结果一行 TSV“行号<TAB>路径<TAB>预览”；汇总输出到 stderr
c16an-json-viewer find data.json KH0001                  # 包含该字符串
c16an-json-viewer find data.json '"KH0001"' --limit 100  # 完全匹配，最多 100 个结果
c16an-json-viewer find -i data.json 'hà nội'             # 不区分大小写
c16an-json-viewer find -i -a data.json 'ha noi'          # 并忽略重音（匹配 "Hà Nội"，NFC 与 NFD 均可）

# 把数组导出为 CSV（带 BOM 的 UTF-8，Excel 可直接打开）；默认写到原文件旁的 data.csv
c16an-json-viewer csv data.json '$.items'
c16an-json-viewer csv data.json '$' -o D:\out\table.csv     # 根节点处的数组

# 数组字段统计：TSV 表输出到 stdout，汇总输出到 stderr
c16an-json-viewer stats data.json '$.items' > profile.tsv

# 按 JSONPath 输出原始值（可直接粘贴从图形界面复制的路径）
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

`check` 的错误示例（越南语输出：“偏移 96 处 JSON 无效：数字不能有多余的前导 0”）：

```text
Lỗi: JSON không hợp lệ tại offset 96: số không được có chữ số 0 thừa ở đầu
  tại dòng 4, cột 29 (offset 96)
  │     {"mã": "KH02", "số dư": 01}
  │                             ^
```

出错时，程序输出错误信息以及行、列和偏移量（如有），并返回非 0 退出码。若要用图形界面打开与命令同名的文件
（例如名为 `get` 的文件），请带上目录：`./get`。

路径语法：`$`、`.key`（ASCII 标识符）、`['任意键']`（用 `\'` 和 `\\` 转义）、`[索引]`。图形界面始终生成
`$.a['x y'][3]` 形式的路径。

## 性能（摘要，详见 `BENCHMARK.md`）

| 指标 | 结果 |
|---|---|
| 单线程索引（热缓存），1 GB 与 5 GB，3 种形态 | 525–679 MiB/s |
| 打开 1 GB 文件到显示根节点 | 1.05–1.23 秒 |
| 展开 5000 万元素数组：首次 / 之后 | 646 ms / < 0.1 ms |
| 搜索 1 GB 并定位（检查点在后台建立） | 搜索 120 ms + 后台 0.9 秒；UI 仅耗时 54 ms |
| 可见行超过 100 万时的一帧 | ~8 ms（调试版） |
| 严格结构检查（`check`），1 GiB | 2.8–3.4 秒（300–380 MiB/s） |
| 紧凑 1 GiB / 美化 256 MiB | 4.1 秒 / 1.2–1.4 秒 |
| 压缩 `.zip` 1 GiB（Deflate 9，4 核） | 5.3 秒，压缩到 13.4% |
| 应用一次编辑 / 保存，1 GiB 文件 | ~2.6 秒 / ~0.5 秒 |
| 导出 CSV：200 万个对象的数组（251 MiB）/ 7150 万个元素（924 MiB） | 3.0 秒 / 12.6–13.8 秒 |
| 上述两个数组的字段统计 | 2.9 秒 / 11.8 秒 |

## 已知限制

- **文件打开期间不要修改它。** 文件通过 `mmap` 映射。如果其他进程在查看期间修改或截断文件，显示的数据可能
  出错，甚至进程会收到 `SIGBUS`。这是代码中出现 `unsafe` 的唯一原因（`crates/jv-core/src/source.rs`，附有
  `// SAFETY:` 注释）。
- **为了速度，索引不完整检查 JSON 语法。** 例如 `{"a" 1}` 仍能建立索引。括号不匹配、字符串未闭合或多余数据等
  结构错误仍会附带偏移量报告。局部语法错误在展开到包含错误的节点时由 Navigator 报告。完整检查请使用
  **工具 → 检查 JSON 结构**（`F7`）或 `check` 命令。
- **索引内存 = 32 字节 × 容器数量。** 容器密集的 JSON 可能需要很大的索引，例如 5 GB 的 `deep` 数据需要约 5 GB
  索引内存。只包含数字或字符串的数组占用很少。
- **首次展开大数组深处的某一页** 时需要遍历整个容器一次以建立检查点，5000 万–7000 万个元素约需 0.6–0.9 秒。
  结果会被缓存，之后瞬间完成。
- **搜索** 同时作用于键和值。不区分大小写只合并 UTF-8 长度相同的大小写字母对（足以覆盖越南语和所有常见拉丁
  字母）；`ẞ`、`İ`、开尔文符号 `K` 等少数罕见字符只能按输入原样匹配。忽略重音只适用于越南语字母（`ä`、`ç`、
  `ñ` 保持不变），且每个字母最多两个独立符号。普通搜索按文件中转义后的原始字节比较（例如 `\"`），而不是解码后的
  字符串。精确搜索（`"…"`）会自动转义查询中的 `"` 和 `\`，但文件中用 `\u00e9` 代替 `é` 写出的字符串不会匹配。
- **对象中的重复键**：每个键显示为单独一行；`get` 命令和 JSONPath 取第一个出现的键。重命名键和插入元素不检查
  重复键。
- **编辑大文件会占用内存**：首次编辑会把全部数据复制到内存（1 GB 文件约多占 1 GB，应用修改时暂时约 2 GB）。
  每次编辑都会重新索引全部数据（1 GiB 约 2.6 秒）。
- **分解形式（NFD）的越南语文本**，即字母 + 独立符号（常见于 macOS 上生成的文件），^、˘ 以及 ơ/ư 的钩可能显示
  在错误的位置：Roboto 字体缺少这些组合符号。数据本身不变；常见的预组合形式（NFC）可正确显示。
- **CJK 字体是子集**，只包含界面翻译用到的字符，因此 *JSON 数据中* 的中文、日文或韩文可能显示为方框。数据本身
  不变。
- **只支持 UTF-8。** 字符串中的非法 UTF-8 以有损方式显示（`�`），不影响查看；结构检查命令会将其报告为错误。
- **美化嵌套很深的文件会使文件膨胀**：每行按深度缩进，因此嵌套 100,000 层的字符串会产生约 20 GB 缩进。普通数据
  （几十层）约增大 1.5 倍。
- **结构检查基于语法而不是值**：`1e999` 这样的超大数字是合法的（不受 `f64` 限制）；单独的 `\uD800` 在语法上合法，
  不会报错。紧凑/美化保留数字和字符串的原始写法（`1.50` 仍为 `1.50`，`\u00e9` 不会变成 `é`）。
- 索引为单线程且未使用 SIMD。可改进方向：SIMD 扫描和多线程并行索引。

## 验收标准

- [x] 打开 1 GB 文件后 3 秒内显示根节点（实测 1.05–1.23 秒）；索引在后台运行，UI 不会卡顿。
- [x] 热缓存下单线程索引 ≥ 500 MB/s（实测 525–679 MiB/s）。
- [x] 首次展开 5000 万元素数组 < 1 秒（646 ms），之后瞬间完成。
- [x] 可见行超过 100 万时滚动流畅（测试 `million_visible_rows_render_only_viewport`）。
- [x] 搜索能找到并展开到正确的节点（无头测试以及用 1 GB 文件在真实 GUI 上验证）。
- [x] 复制路径得到可用于 `get` 命令的 JSONPath（测试 `get_roundtrip` 覆盖所有节点）。
- [x] 规格中的所有边界情况均有测试并通过；Navigator ↔ serde_json 的 proptest 运行 1,000 个用例。
- [x] 结构检查在 281,769 个随机生成的近似合法 / 损坏 JSON 样本上与 `serde_json` 一致（0 差异）；紧凑和美化
      保持值不变。
- [x] Clippy 与 fmt 无警告；README 包含构建、使用说明和已知限制。

## 开发与发布

- 每次推送到 `main` 或创建拉取请求时，GitHub Actions 会在 Linux 和 Windows 上运行 `cargo fmt --check`、
  `clippy` 和 `cargo test`（`.github/workflows/ci.yml`）。
- 发布：创建形如 `v0.4.0` 的标签并推送（`git tag v0.4.0 && git push origin v0.4.0`）。`release.yml` 工作流会
  构建 Windows 版本，只把 exe 打包为 zip 并附加到 Releases 页面。
  快速指南位于 `assets/guide/{vi,en,ko,zh}.txt`，构建时嵌入 exe。

## 支持作者

如果 c16an JSON Viewer 对你有帮助，欢迎通过 MoMo 请作者喝杯咖啡 ☕：
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** —— 或在应用中选择
**帮助 → 请作者喝杯咖啡**。

## 许可证

MIT —— 见 [`LICENSE`](LICENSE)。

应用内置字体：Roboto 与 Roboto Mono（© The Roboto Project Authors），以及 Noto Sans CJK SC 子集（© Adobe），
采用 SIL Open Font License 1.1 —— 见 [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt) 和
[`assets/fonts/OFL-NotoSansCJK.txt`](assets/fonts/OFL-NotoSansCJK.txt)（应用中 **帮助 → 许可证** 也可查看全文）。
