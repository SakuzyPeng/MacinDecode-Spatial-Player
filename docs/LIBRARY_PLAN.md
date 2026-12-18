# 曲库化改造方案

**状态**：方案，尚未实现（2026-12-18）。作者已同意把香农的代码直接移植进来，见[来源与许可](#来源与许可)。
确认后按阶段落地；每落地一个阶段，就把它定下的约定并入
[PLAYLISTS.md](PLAYLISTS.md)、[STORAGE.md](STORAGE.md)、[ARCHITECTURE.md](ARCHITECTURE.md) 与用户手册，
并从本文删去已落地的部分。

本文回答一个问题：把香农播放器（`shannon-player`）的曲库与元数据能力吸收进 Spatial Player，要做什么、
按什么顺序做、哪些代码直接移植、哪些必须按 Spatial 的约束改写。界面仍用 egui/eframe，三维场景仍在窗口中央；
普通格式播放、无缝换曲和界面换肤不在本文范围内。

## 目标

做完之后：

- 播放列表的每一行显示标签里的标题、艺人、专辑和封面，而不是文件名；判不出的字段留空，或标明是推断出来的。
- 可以指定几个曲库文件夹，后台增量扫描，按专辑、艺人、歌曲浏览和搜索。
- 文件被移动或改名后，下次扫描按内容认出它，自动接回所有播放列表，不必再逐个 **Locate file…**。
- 标签写错了能在播放器里改，修改不写回文件，重扫也不覆盖；可以收藏。

保持不变：

- 播放列表语义：浏览与播放分离、锚点修复、断点续播、失败条目保留（[PLAYLISTS.md](PLAYLISTS.md)）。
- 只播 AC-4、APAC 与 E-AC-3；不改写音频、图片或歌词文件；不联网取元数据。
- `player-library` 线程仍是 SQLite 的唯一持有者；数据库损坏时保留原文件并报错，不新建空库。

## 现状与差距

| | Spatial 现状 | 香农的做法 |
| --- | --- | --- |
| 列表行 | `▶ 01  文件名`，34 px 单行（`src/playlist_ui.rs`） | 标题、艺人、专辑、封面 |
| 媒体身份 | `media.path` 唯一，整数主键；文件移走后手动 Locate file | 内容哈希曲目 ID，重扫自动接上 |
| 标签 | 只在歌词与导出时读 MP4 `ilst` 的 `©nam`、`©ART`、`aART`、`covr`、`©lyr`，外加同目录的 `cover` / `folder` / `front` / `album` 图（`src/lyrics/source.rs`） | 扫描时探测并缓存，每个字段记来源 |
| 曲库 | 无，只能手动添加文件 | 文件夹增量扫描，跳过包目录 |
| 专辑归组 | 无 | 两遍聚合、组内多数决、封面只合并不拆分 |
| 元数据编辑 | 无 | 覆盖层，只存改过的字段，三态补丁 |
| 收藏 | 无 | 以曲目 ID 为键 |
| 搜索 | 无 | 全局搜索 |

## 吸收原则

### 照搬的思想

下面这些在香农里都是踩过坑才定下的，对 Spatial 同样成立（出处是 `shannon-player` 的 `CLAUDE.md` 与 `core/src/`）：

1. **识别与播放分开**：扫描如实记录读到的东西；播不了是播放器的事，不能因此在扫描阶段丢文件。解析失败计数上报，不静默丢弃。
2. **判不出就留空**：年份、碟号、声道布局、时长读不到就是 `None`，不拿 0、容器名或声道数冒充。
3. **字段来源**：每个会被推断的字段记 `Tag` / `Folder` / `FileName` / `Majority` / `Unknown` / `UserEdit`，界面据此区分「文件里写的」和「我们猜的」。
4. **探测版本号**：探测逻辑每增强一次就加一，只重扫版本落后的条目。
5. **增量判据是 stat 加版本**：文件大小与修改时间都没变、探测版本也没升，才复用缓存。两项要一起比：单看大小会漏掉等长改写，单看时间会被保留修改时间的复制骗过。
6. **确定的结论与瞬态错误分开**：「不是空间音频」「标签损坏」这类结论可以缓存；文件读不到、外接盘没挂载这类错误不缓存，下次再试。
7. **可重建的与不可重建的分开存**：探测结果与封面缩略图删了能重建；用户改过的元数据与收藏不能，按用户数据对待。
8. **封面只作合并证据，不作拆分依据**；**专辑 ID 由聚合派生，只用于会话内导航，绝不落盘当键**。
9. **覆盖层**：只存被改过的字段（没改的字段随重扫更新），补丁分三态（没动 / 撤销 / 改值），键用曲目内容 ID，并且与媒体表之间**刻意没有外键**——文件暂时不在时，修改要原地等它回来。

### 按 Spatial 改写的部分

1. **曲目 ID 按访问单元取样，不按文件字节偏移**（见[内容 ID](#内容-id)）。香农跳过文件头 128 KiB，再取头、中、尾三段字节，并把文件长度算进哈希。MP4 改标签会改写 `moov`；`moov` 在文件头时，它的长度一变还会平移整个 `mdat`。只要文件长度一变，香农的 ID 就断了。Spatial 本来就有 MP4、CAF 和裸流解析器，可以直接对编码数据取样。
2. **不引入 lofty 与 Symphonia**：Spatial 只需要 MP4 `ilst` 和 CAF `info`，前者已经在 `src/lyrics/source.rs` 里解析过。哈希用已有的 `sha2`（皮肤去重同样用 SHA-256），不新增 `blake3`。
3. **数据库损坏不重建**：香农把损坏的库改名为 `.corrupt` 后新建空库；Spatial 的约定是保留原文件并报错（`Store::open` 里写明「A malformed database must never be replaced with a fresh empty library」）。播放列表是用户数据，沿用 Spatial 的做法。
4. **播放列表条目仍引用 `media` 行**：内容 ID 只是 `media` 的一个属性，用来重连和去重，不替代 `media.id`。条目、光标、锚点和断点的事务逻辑一行不动。
5. **工作线程交给界面的是数据，不是文本**：「未知艺人」「群星」「未知专辑」是枚举值，绘制时经 `tr` 格式化，切换语言立即生效。香农则把 `Various Artists` 作为字符串写进了艺人字段。
6. **同一作品的不同编码版本不折叠**：同一首歌的 AC-4、E-AC-3 JOC 与 APAC 版本常被并存对比，曲库把它们作为「版本」并列显示。这对应香农「规格一致才算副本」那一条：只有内容 ID 相同（同一段编码数据的拷贝）才合并成一项。
7. **非空间编码不入曲库**：`.m4a` / `.mp4` 里很多是 AAC 或 ALAC。香农收宽扩展名，是因为它要播；Spatial 播不了，列出来只会把真正的空间音频淹没。扫描按 sample entry 判定编码（`ac-4`、`ec-3`、`apac`，加密的 `enca` 看 `frma`），其他编码只计数，报告「跳过 N 个非空间音频文件」。注意 `media::OpenedMedia::codec` 目前把既没有 AC-4 也没有 E-AC-3 轨道的 MP4 一律归到 APAC 分支，扫描需要更细的判定，不能直接复用它的结论。

### 直接移植的代码

香农的下列代码直接移植过来，再按本项目的约定改写。移植基准是香农 `main` 的 `41cec0c`。

| 香农源文件 | 用在 | 阶段 | 改写要点 |
| --- | --- | --- | --- |
| `core/src/cover.rs`：正方形合成、Lanczos3 逐档缩小、中位色打底 | 封面缩略图 | 1 | 档位从 128 / 512 / 1024 改为 egui 实际显示的尺寸；内容指纹改用 SHA-256 |
| `core/src/cache.rs`：`RawTrack::is_fresh` | 增量判据 | 2 | 版本号换成本项目的探测版本 |
| `core/src/scan.rs`：`PACKAGE_DIR_EXTS`、`is_package_dir` | 扫描遍历 | 2 | 遍历沿用 `file_catalog::scan` 的写法（`symlink_metadata`，不跟随符号链接），不引入 `walkdir` |
| `core/src/id.rs`：`sample_offsets`、`read_up_to` | 裸流的内容 ID | 2 | 去掉跳过文件头那一步，因为裸流没有标签区 |
| `core/src/scan.rs`：`aggregate` 及 `album_group_key`、`majority`、`merge_groups_by_cover`、`strip_disc_suffix`、`folder_hint`，连同归组测试 | 专辑归组 | 3 | `Various Artists` 改为枚举值；专辑 ID 仍只在会话内使用 |
| `core/src/scan.rs`：`dedupe_within_album` 里的 `title_key` | 版本并列 | 3 | 改用来匹配同一作品的不同编码版本，例如标题末尾多了「(Dolby Atmos)」的那一版 |
| `core/src/overrides.rs` | 元数据覆盖 | 4 | 去掉 ts-rs；三态补丁的 serde 写法（数字字段用 `Option<Option<u16>>`）原样保留 |
| `core/src/collections.rs`：收藏模型 | 收藏 | 4 | 曲目按内容 ID；专辑存收藏当时全部成员的内容 ID 分组快照；艺人只能按名字，改名会落空，香农已如实记下这一点。播放列表就在侧栏，不需要「收藏播放列表」 |

不移植的部分：

- `core/src/id.rs` 对 MP4 与 CAF 的做法：改为按访问单元取样，见[内容 ID](#内容-id)。
- `core/src/scan.rs` 里 `dedupe_within_album` 的去重判据：它主要在弥补字节级 ID 对元数据敏感的问题——导入工具留下的拷贝
  只差几十字节元数据，在香农里就是两个 ID。按访问单元取样后，这类拷贝天然同 ID，按 ID 合并即可；内容 ID 不同的，
  按上面「按 Spatial 改写的部分」第 6 条作为版本并列，不再猜它是不是副本。
- `core/src/db.rs`：本项目有自己的库结构、迁移规则和损坏策略。
- `core/src/probe/`（lofty、Symphonia）、`audio/` 播放引擎、ts-rs 契约与整个前端。

移植来的代码统一这样改写：注释译成英文（本项目的代码注释全是英文）；按 Rust 2024 和本项目的 `clippy::pedantic`
（`-D warnings`）修正，必须压制的地方用带 `reason` 的 `#[allow]`；交给界面的字符串哨兵换成枚举；测试跟着代码一起移植，
改用本项目的类型。香农注释里提到作者私有项目的地方（`core/src/cover.rs` 有两处）直接删去，不带进本项目，也不写出项目名。

## 数据模型

`library.sqlite3` 从 v1 升到 v2。v1 的 `playlists`、`media`、`entries`、`session` 与 `metadata` 原样保留，只加列和加表。
下面是结构草图，列名以实现为准，约束不变：

```sql
CREATE TABLE library_roots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path BLOB NOT NULL UNIQUE,  -- 与 media.path 同一种原生无损编码
  position INTEGER NOT NULL
);

-- 媒体身份：内容 ID 不唯一，同一段编码数据可以有多份拷贝
ALTER TABLE media ADD COLUMN content_id TEXT;            -- 'c1-…'，未算出为 NULL
ALTER TABLE media ADD COLUMN root_id INTEGER
  REFERENCES library_roots(id) ON DELETE SET NULL;       -- 扫描时发现它的曲库根；手动添加为 NULL
CREATE INDEX media_content ON media(content_id);

-- 可重建：删掉只会触发重新探测
CREATE TABLE media_probe (
  media_id INTEGER PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE,
  probe_version INTEGER NOT NULL,
  stamp TEXT NOT NULL,        -- 探测时的文件大小与修改时间
  tags TEXT NOT NULL,         -- 读到的原始标签（JSON，只含读到的字段）
  format TEXT NOT NULL,       -- 编码、容器、采样率、布局、时长等（JSON，判不出留空）
  cover_key TEXT              -- covers/ 下的缩略图键，无封面为 NULL
);

-- 不可重建：用户劳动，刻意不对 media 建外键
CREATE TABLE track_overrides (
  content_id TEXT PRIMARY KEY,
  fields TEXT NOT NULL,       -- 只含被改过的字段
  updated_at INTEGER NOT NULL
);
CREATE TABLE favorite_tracks (
  content_id TEXT PRIMARY KEY,
  added_at INTEGER NOT NULL
);
CREATE TABLE favorite_album_groups (  -- 一笔专辑收藏 = 收藏当时全部成员的内容 ID
  group_id INTEGER NOT NULL,
  content_id TEXT NOT NULL,
  PRIMARY KEY (group_id, content_id)
);
CREATE TABLE favorite_artists (       -- 只能按名字，改名会落空
  name TEXT PRIMARY KEY,
  added_at INTEGER NOT NULL
);

ALTER TABLE playlists ADD COLUMN kind TEXT NOT NULL DEFAULT 'user';  -- 'user' 或 'now-playing'
```

几条约束：

- **何时删除 `media` 行**：既不被任何条目引用、也不属于任何曲库根的行可以清掉，`media_probe` 随之级联删除；
  `track_overrides` 与三张收藏表不受影响，文件回来时按内容 ID 接上。被条目引用的行永远不自动删除
  （`entries.media_id` 本身就有外键）。
- **移除曲库根**不删除任何 `media` 行，只把 `root_id` 置空；仍在播放列表里的文件照常可播。
- **曲库根不互相嵌套**：新增的根落在已有根之内，或包含已有根时，提示合并，而不是重复扫描同一批文件。
- **`covers/`** 是数据目录下的缓存目录，删掉后按需重建，要写进 [STORAGE.md](STORAGE.md) 的目录清单。
- 曲库浏览状态（分组方式、搜索词）可以落盘；**专辑 ID 不落盘**。

## 内容 ID

格式是 `c1-` 加 SHA-256 的前 24 个十六进制位。参与哈希的内容：

| 输入 | MP4 / M4A | CAF（APAC） | 裸 `.ac4` / `.ec3` / `.eac3` |
| --- | --- | --- | --- |
| 版本标签 | `content-id-v1` | 同左 | 同左 |
| 编码与配置 | 所选轨道 sample entry 里配置盒的原始字节、采样率 | `desc` 与 magic cookie（若有）、采样率 | 无 |
| 规模 | 样本表里的访问单元总数 | 包表里的包总数 | 文件长度 |
| 取样 | 开头、正中、结尾各 16 个访问单元的编码载荷，按样本表定位，读的是 `mdat` 里的数据，与文件偏移无关 | 开头、正中、结尾各 16 个包，按包表在 `data` 块里定位 | 开头、正中、结尾各 64 KiB 字节 |

为什么这样取：

- **对改标签不敏感**：MP4 与 CAF 的标签不在编码数据里。改标签、把 `moov` 移到文件头或尾、增删 `free` 填充，都不改变访问单元本身。
  裸流没有标签容器，文件字节就是码流，所以直接取字节，也不必像香农那样跳过文件头。
- **不能只取开头**：不同曲目的开头常是数字静音，同一编码器配置下的静音访问单元可以逐字节相同。正中、结尾与总数缺一不可。
- **同一码流换了容器算两首**：裸 `.ec3` 重封装成 `.m4a` 会得到不同的 ID。这种情况少见，为合并它们做额外比对不值得。
- **轨道选择以播放时的规则为准**：MP4 里有多条音轨时，取样的是播放器实际会选的那条。按 `media::OpenedMedia::codec` 与
  `media::ec3::track` 的现行规则：先选 AC-4；没有 AC-4 时，只要存在 APAC 轨道就选 APAC；最后才是未加密的 E-AC-3。
  规则一变，同一文件的 ID 就会变，所以改选轨规则等于改 ID 版本。

版本规则：取样规则一经发布就冻结。要改时新增 `c2`，同时保留 `c1` 的计算函数，用来把 `track_overrides` 与收藏表
里的旧键映射到新键：文件在场时在同一个事务里改写，不在场的旧键原样保留，等文件回来再映射。

开销：每个文件读一次 `moov`（Spatial 已经限定在 64 MiB 以内，常见文件远小于此），再读 48 个访问单元，通常不到 2 MiB。
计算放在扫描线程上，不在界面线程，也不在 `player-library` 线程。

升级后，扫描线程在后台为已有的 `media` 行补算内容 ID。补算之前就已经移走的文件无法自动重连，仍然走 **Locate file…**。

## 标签、格式与封面

**标签来源**：

- MP4 `moov/udta/meta/ilst`：`©nam` 标题、`©ART` 艺人、`aART` 专辑艺人、`©alb` 专辑、`©day` 年份、`©gen` 流派、
  `trkn` 音轨号、`disk` 碟号、`cpil` 合辑、`covr` 封面。把 `src/lyrics/source.rs` 里的 `ilst` 读取提成 `media::tags`
  共用，歌词与导出改读同一份，行为不变。
- CAF：`info` 块的键值（title、artist、album、year、track number 等）。APAC CAF 实际带不带这一块、`apac-container`
  是否暴露它，要先用真实文件确认；没有就留空。
- 裸流：没有标签。标题回落为文件名（`FileName`），专辑回落为所在目录名（`Folder`），封面只认同目录的
  `cover` / `folder` / `front` / `album` 图，与歌词那边的规则一致。

视频文件里的 AC-4 / E-AC-3 音轨同样入库（Spatial 本来就能播），展示规则不变。

**格式摘要**只取不解码就能读到的字段：编码、容器、采样率、APAC 布局、E-AC-3 声道配置，以及时长（MP4 与 CAF
从容器读；裸流的时长要逐帧计数，扫描时留空）。MP4 的 `dec3` 若带 Atmos 扩展标记，徽标可以写 `E-AC-3 JOC`；
这只表示容器声明了什么，实际播放模式仍由首个访问单元决定，并照旧显示在播放状态里。完整信息以检查窗口为准，
摘要与检查报告不一致时以检查报告为准。

**封面**：

- 缩略图沿用香农的 JPEG，存为 `<数据目录>/covers/<SHA-256>-<档位>.jpg`，按图片内容去重；档位按实际显示尺寸
  乘以两倍屏推算（列表行约 64 px，来源卡与专辑页约 256 px）。
- 非正方形封面用移植来的合成在后台补成正方形：原图完整居中，同一张图放大、模糊后铺满四周。只缩小，不放大。
- 解码沿用 `TrackArtwork::decode` 的上限：原始数据 24 MiB、边长 8192 px、分配 128 MiB。
- egui 纹理只为可见行上传，按 LRU 封顶（例如 256 张小图），五万行的列表滚动时不常驻纹理。

## 曲库文件夹与扫描

- 曲库根存在 `library_roots` 表里，用异步文件夹选择器添加，侧栏里可以移除。
- 新增命名线程 `library-scan`，负责遍历、分类、读标签与格式、计算内容 ID、生成缩略图。结果按批（例如每 200 个文件）
  交给 `player-library`，在一个事务里提交；界面通过控制器快照看到进度，`revision()` 只在真正变化时递增。
  手动添加的文件也排进同一条队列，可见行优先。
- 遍历不跟随符号链接，跳过 macOS 包目录（`.app`、`.bundle`、`.logicx` 等，清单参照香农的 `PACKAGE_DIR_EXTS`）；
  用户直接把包指定为曲库根时照扫。候选只看 `model::SUPPORTED_EXTENSIONS`，再按内容分类。
- **给播放让路**：扫描和播放读的是同一块盘。沿用音量均衡调度器（`app/leveling/scheduler.rs`）对欠载的处理：
  检测到欠载后在文件边界暂停，播放稳定十秒后恢复。
- 退出时先停扫描，再排空曲库命令，最后关闭数据库。移除曲库根会取消该根上的扫描。

**自动重连**：扫描到内容 ID 为 C 的新路径时，查出 `content_id = C` 的其他 `media` 行并逐一 stat，读不到（NotFound）的
才算移走了。只有一条移走的行、且新路径还不是别的 `media` 行时，才在一个事务里改写那一行的路径；所有播放列表随之更新，
播放光标按现有 Relocate 的规则修复。以下情况不自动处理，改为提示用户：

- 新路径已经是另一条 `media` 行——与现有 Relocate 的规则一致，避免隐式改变列表成员关系；
- 多条移走的行共享同一个内容 ID（拷贝），无法判断该接回哪一条。

通过 **Add files** 加进来的文件如果与某条移走的行内容 ID 相同，同样提示用户是否接回。外接盘没挂载时，整批文件都读不到，
但只要没找到新位置，就不会触发任何改写，条目照旧留在列表里。

## 界面

- **侧栏**顶部加一个分段切换：「曲库 | 播放列表」。播放列表页就是现在的界面，只是每行信息更多；曲库页是搜索框、
  分组方式（专辑 / 艺人 / 歌曲 / 文件夹）和列表。三维场景始终在中央，曲库不替换它。
- **列表行**改为约 44 px 的两行：左侧 32 px 封面，主行是标题，次行是次要色的「艺人 · 专辑」，右侧是格式徽标
  （`AC-4`、`E-AC-3 JOC`、`APAC 7.1.4`）与时长。推断出来的值用次要色，悬停时说明来源。仍是虚拟行；
  `large_library_ui_render_capacity`（ignored 基准）的断言——不绘制屏外的行——必须继续成立，并对比改版前后打印的中位数与 p95。
- **专辑**在曲库页里展开为按碟号、音轨号排序的曲目。音轨号缺失时显示占位，不拿列表序号顶替：香农实测过，序号会和别的曲目的真实音轨号撞号。
  同一作品的不同编码版本并列在同一行下。
- **搜索**在不可变的曲库快照上过滤，快照随扫描批次更新；如果过滤超过一帧的预算，就移到工作线程，按请求 ID 丢弃过期结果。
- **来源卡**（`draw_source_card`）加上封面与标题、艺人、专辑，格式摘要放在原有信息之前。
- **编辑元数据**对话框只提交用户真正动过的输入框，每个字段可以单独还原；专辑级编辑在写入时展开成逐曲记录。
- **文案**新增 `i18n/en/library.ftl` 与 `i18n/zh-CN/library.ftl`，同一次改动补齐两种语言，数量用 Fluent 的复数规则。
  标题、艺人、专辑等内容不翻译。
- 升级后，已有播放列表立即可用：行先显示文件名，探测完成后换成标题。

## 从曲库播放

建议新增一个系统播放列表「正在播放」（`playlists.kind = 'now-playing'`）。在曲库里播放专辑、艺人或选中的歌曲时，
在一个事务里替换它的条目，并从所选那首开始。播放光标、锚点、播放模式和断点全部沿用现有逻辑；浏览别的列表时，
底部控制仍然跟随它。它不能删除，可以「另存为播放列表」。

另一条路是引入独立于播放列表的队列。那要改写光标与断点的事务语义，代价大得多，本方案不采用。

## 迁移（v1 → v2）

按 [PLAYLISTS.md](PLAYLISTS.md) 已经写下的规则：

1. 打开 v1 之后、改动任何结构之前，用 SQLite backup API（`rusqlite` 已启用 `backup` feature）把整个库连同已提交的
   WAL 内容备份为同目录的 `library.sqlite3.v1-backup`，同步落盘，再打开备份做一次 `quick_check`。
2. 在一个 `IMMEDIATE` 事务里加列、建表，写入 `user_version=2`。
3. 任何一步失败都回滚，保留 v1 与备份，在界面上报错，不新建空库。
4. 迁移本身不计算内容 ID、不探测，这些由扫描线程在后台补齐；`media_probe` 为空的 v2 是合法状态。
5. 旧版程序打开 v2 时，`Store::open` 现有的版本检查会拒绝并保留原库（「Unsupported library version…」）。
   降级的办法是用备份文件替换，这一点要写进 [STORAGE.md](STORAGE.md) 与 README 的升级说明。
6. `application_id` 与平台检查保持不变。

## 线程与门控

- 新增的线程只有 `library-scan`，要写进 `CLAUDE.md` 的线程表。现有的 `track-artwork-and-lyrics`（`src/lyrics/source.rs`）
  也不在那张表里，阶段 1 改到这个文件时一并补上。
- 曲库代码只依赖 `macindecode-ac4-mp4`、`apac-container`、`image`、`sha2` 与 `rusqlite`，都是无条件依赖，
  所以每个构建里都有，包括 `--no-default-features` 的检查外壳和 Linux，不需要新的 cfg。
- 没开 `openjoc` 时，裸 E-AC-3 仍按内容识别为 E-AC-3 并入库，播放时沿用 `media::EC3_DISABLED` 的说明——识别与播放分开。
- 每个阶段都要在默认特性和 `--no-default-features` 下各跑一遍 `cargo test`、`cargo clippy --all-targets -- -D warnings`
  与 `cargo fmt --all -- --check`。

## 分阶段

每个阶段单独可发布，前一阶段不依赖后一阶段的界面。

| 阶段 | 内容 | 验收 |
| --- | --- | --- |
| 0 | v2 结构、迁移与备份，文档 | 带多个列表、播放光标和 `track-loudness-v1/` 记录的 v1 夹具迁移后逐项相同；中途注入失败时 v1 完好；重复打开幂等；备份是可打开的 v1 库；旧版拒绝打开 v2 |
| 1 | 手动添加的条目也读标签、格式与封面；列表行与来源卡改版；`ilst` 读取提成共用模块；移植封面合成 | MP4 与 CAF 显示标签，裸流按文件名和目录回落并标明来源；删除 `covers/` 后自动重建；界面线程不做文件 IO；容量基准的断言成立 |
| 2 | 内容 ID、曲库根、增量扫描、自动重连；移植增量判据、包目录清单与裸流取样 | 改标签（等长与变长）、`moov` 头尾互换、增删 `free`、改名与移动后 ID 不变；开头相同的两首 ID 不同；没变的文件不重读；欠载时暂停；重连的三种情形各有测试，且列表与光标完好 |
| 3 | 曲库页：专辑、艺人、歌曲、文件夹、搜索；移植归组规则；版本并列；「正在播放」 | 移植来的归组测试全部通过（合辑、60% 多数决、封面只合并不拆分、`Disc N` 后缀等），另补版本并列的用例；浏览与播放分离在「正在播放」下仍成立 |
| 4 | 编辑元数据与收藏；移植覆盖层与收藏模型 | 三态补丁；取消专辑收藏时删掉整组；文件移走再回来后修改与收藏仍在；编辑前后音频文件的大小与修改时间不变 |

每个阶段同步更新 [PLAYLISTS.md](PLAYLISTS.md)、[STORAGE.md](STORAGE.md)、[ARCHITECTURE.md](ARCHITECTURE.md)、
两种语言的用户手册、两种语言的 README（功能、数据目录内容、升级说明），以及 `CLAUDE.md` 的线程表和持久化一节。

扫描速度与内存不预先承诺数字：阶段 2 先用合成文件跑容量测试，再用本地曲库实测，把结果记进文档。
曲库页需要整库快照来归组，阶段 3 用十万条的容量测试确认它的内存占用。

## 待确认

1. **曲库放在哪**：侧栏标签页（推荐，场景始终可见），还是独立窗口。
2. **从曲库播放**：「正在播放」系统列表（推荐），还是独立队列。
3. **非空间编码的 m4a**：只计数（推荐），还是列出并灰显。
4. **收藏**：移植香农的收藏模型（推荐：曲目按内容 ID，专辑按成员快照，艺人按名字），还是用一个普通播放列表代替。
5. **内容 ID 的取样参数**：先按每段 16 个访问单元实现，阶段 2 用真实曲库测一次耗时与碰撞再定稿；定稿后冻结。

## 来源与许可

设计思路来自 `shannon-player` 的 `core/src/` 与它的 `CLAUDE.md`；[直接移植的代码](#直接移植的代码)一节列出的部分直接移植。

2026-12-18，作者决定把香农的这些代码移植进本项目，按本项目的 MIT 许可发布。截至 `41cec0c`，香农的 163 个提交只出自
作者本人与 Claude，移植范围内的源码也没有第三方版权声明，所以不涉及他人授权，About 页的第三方许可清单也不因此变化。
`core/src/cover.rs` 的中位色打底与 2% 正方形容差参考的是作者自己的另一个项目，同样不涉及他人。

代价要记清楚：同一份代码在香农里是 AGPL-3.0-only，在这里是 MIT，任何人都可以从本项目按 MIT 取用，包括用在闭源软件里。
已经以 AGPL 发布的香农版本不受影响。

为了日后能核对许可来源，每个移植来的模块都在模块注释里写明香农的源文件与提交号，移植提交的提交信息也同样写明。
