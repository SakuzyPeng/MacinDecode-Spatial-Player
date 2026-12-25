# 数据目录与托管文件夹

播放器沿用最新版的多播放列表数据库、JSON 设置和 eframe 窗口存档，详见 [PLAYLISTS.md](PLAYLISTS.md)。数据目录由应用 ID `com.macinrender.macindecode-spatial-player` 决定；改名前的目录只在下文「从旧应用 ID 迁移」描述的条件下复制一次。

- macOS：`~/Library/Application Support/com.macinrender.macindecode-spatial-player/`
- Windows：`%APPDATA%/com.macinrender.macindecode-spatial-player/data/`
- Linux：`${XDG_DATA_HOME:-~/.local/share}/com.macinrender.macindecode-spatial-player/`
- 开发隔离：`MACINDECODE_PLAYER_DATA_DIR` 或命令行 `--data-dir PATH`。

设置文件从 v2 起将 HpTF 的共享方案、分耳方案和双耳旁路状态保存在 `preferences.output.headphones`。加载 v1 或 v2 后，下一次保存会写入 v3，并按原有流程备份旧文件。

## 界面语言

`settings.json` 中的 `preferences.language` 取 `"system"`（默认）或语言目录标签 `"en"`、`"zh-CN"`。
本构建不认识的值（可能由更新的版本写入）按 `"system"` 读入，不会把设置文件当成损坏；新增该字段不改变
设置文件版本。启动时 `preferences::startup_controls` 预读语言和快捷键，让窗口一打开就是该语言，完整读入仍走
曲库线程。约定见 [I18N.md](I18N.md)。

## 快捷键

`preferences.shortcuts` 只记录改过的动作，未改的随版本的默认值走。键是动作名，值是按键列表，`null` 表示这个位置没有按键：

```json
"shortcuts": { "play-pause": ["Space", null], "next": ["Shift+Command+Right"] }
```

修饰键写作 `Control`、`Alt`、`Shift`、`Command`，其中 `Command` 在 Windows 和 Linux 上是 Ctrl，`Control` 只在 macOS 上有意义。
用 Shift 输入的标点按键位保存。例如在美式键盘上输入 `?` 会保存为 `Shift+Slash`，与 `/` 转头时的微调共用同一个组合。
读入时，认不出的动作忽略，认不出或不允许的按键让该动作保持默认。两个动作写了同一个键时，页面上靠后的动作得到它；
用户选的键优先于其他动作的默认键。新增该字段不改变设置文件版本。
曲库加载期间也能修改快捷键。完整设置送达后，只把这期间改过的键位应用到读入的设置，保留从备份恢复的其他键位。

## 响度归一化

`settings.json` v3 中的 `preferences.volume_leveling` 取 `off`（默认）、`wait` 或 `fast`。
读取 v1/v2 时，旧开关的 `false` 和 `true` 分别迁移为 `off` 和 `wait`。整曲测量结果由曲库线程写入
`library.sqlite3` 的 `metadata` 表，键以 `track-loudness-v1/` 开头。每条只保存综合响度和线性真峰值，
回放时再计算增益。播放器不写入音频文件，也不保存整曲 PCM。
AC-4 的新测量使用 `ac4-fast-v1/` 子键，未命中时仍可读取原有的严格解码结果。
只有响度测量启用 A-JOC Full 的 Fast DSP，实际播放和视频导出保持 BitExact。
OpenJOC 0.23 修正了重建尾部增益和跨帧元数据时序。E-AC-3 使用 `openjoc-0.23/` 子键，按需重新测量，保留其他编码的缓存。

键摘要包含平台、媒体路径、文件大小、修改时间、首尾各最多 4096 字节、测量路径和对应的渲染参数。
外部 SOFA、耳机曲线和房间配置等输入还计入文件大小与修改时间。多个播放列表中引用同一文件且配置相同的条目可复用结果。
主音量、静音、播放位置和实时头部朝向不参与匹配。取消或失败的分析不会保存部分测量。

## 本地歌词

`preferences.lyrics` 保存布局、显示选项、切换时长和可选的查找目录。逐曲关联按媒体原生路径记录，
包含外部歌词路径和毫秒偏移。解除关联后保留非零偏移。歌词正文、封面像素和字形图集只在运行时使用。
播放器不会改写音频、图片或歌词文件。旧设置缺少这些字段时使用默认值，曲库数据库结构保持不变。

## 从旧应用 ID 迁移

改名前应用 ID 是 `com.macinrender.macindecode-ac4-player`，数据目录跟着它走。`preferences::migration`
在 `DataDirectory::acquire` 里、加锁之前处理一次，规则如下：

- **只在默认位置**：显式 `--data-dir` 或 `MACINDECODE_PLAYER_DATA_DIR` 没有前身，不迁移。
- **只在新目录不存在时**：新目录一旦存在（哪怕是空的），就以它为准，永不覆盖。
- **复制，不搬移**：先拿旧目录的 `player.lock`，旧版仍在运行就报错退出、什么都不建；拿到锁后把整棵树
  复制到同级的 `<新目录>.migrating`（逐文件 fsync，跳过 `player.lock`，符号链接按它指向的文件复制），
  完成后一次 `rename` 成新目录。中断留下的 `.migrating` 下次启动删掉重来，不会被当成已迁移的数据。
- **旧目录原样保留**：只多写一份说明去向的 `MOVED.txt`，旧版仍能用它启动。
- **失败即报错，不新建**：若迁移失败就开一个空目录，新目录存在后再也不会迁移，用户会以为数据丢了。

设置里的 SOFA、HpTF 与托管房间清单都保存为绝对路径。`AppPreferences::relocated` 在每次加载设置时把
落在旧目录下的路径换到新目录——每次而不是一次，这样日后从旧目录拷回来的 `settings.json` 也能找到副本。
数据库里的媒体路径不在数据目录内，SOFA / HpTF 索引存的是相对路径，二者都不需要改写。
macOS 的 Atmos 标识辅助音轨是缓存，换到新 ID 的缓存目录后按需重新生成，不迁移。

业务目录含 `library.sqlite3`、`settings.json`、`app.ron`。从 v1 升级时会留下完整副本 `library.sqlite3.v1-backup`，重名时追加 `.2`、`.3` 等后缀。**管理播放列表** 显示本次升级的备份文件名，确认无需回退后可以删除（见 [PLAYLISTS.md](PLAYLISTS.md#数据库版本)）。`sofa/` 放 HRIR，`hptf/` 放 AutoEq 耳机补偿曲线，`rooms/` 存放已导入的房间包。同一数据目录仍由现有操作系统文件锁保护。设置与播放列表继续通过 `LibraryController` 的单一工作线程提交，原有损坏保护、备份、浏览/播放分离及断点恢复均保留。

`library.sqlite3` 中的 `track_overrides` 和三张 `favorite_*` 表保存用户的编辑与收藏。重新扫描无法重建这些记录。
表结构沿用 v2，备份曲库时应保留这些表。详见[编辑信息与收藏](PLAYLISTS.md#编辑信息与收藏)。

`sofa/` 和 `hptf/` 共用 `file_catalog` 的同一套机制，只由 `Kind` 区分接受的扩展名和用户看到的名词。后台递归扫描，不跟随符号链接；导入先写同目录临时文件，完成并同步后原子提交；同名同内容复用，不同内容追加指纹与序号，取消时删除本次临时文件。相对路径、SHA-256 和文件状态作为版本化派生索引写入现有 SQLite `metadata`，不更改媒体库 schema 或覆盖用户设置。

派生名称全部来自 `Kind::slug`：工作线程是 `<slug>-catalog`，临时文件前缀是 `.<slug>-import-`，索引键是 `<slug>-index-v1`。SOFA 的 slug 就是 `sofa`，因此 `sofa-index-v1` 与旧版本写入的键一致，升级不会丢索引。一个文件夹只收自己的扩展名：`.sofa` 不会被当成补偿曲线，`.txt` 也不会被当成 HRIR，扫描时同样只清点自己那一类。

Audio settings 的两个文件选择器分处 `HRTF` 与 `Headphones` 两页，各自默认打开对应的文件夹，外部选择的文件复制进去之后再交给对应的异步切换机制：SOFA 走 HRTF 热切换，补偿曲线走 `adm_scene_output_set_hptf_ex`。已有的外部路径继续有效。扫描本身不证明格式合法——`hptf/` 里任何 `.txt` 都会被列出——真实解析由 MacinRender 在调用线程同步完成，失败沿用现有输出设置恢复行为。缺失条目保留在索引中。点行内的 **Forget** 可移除该条记录，**Clear missing (数量)** 可清空当前列表的全部缺失记录。文件重新放回目录后，刷新即可再次发现。

文件列表将可读取条目显示为 `available`，将当前原生双耳输出实际启用的文件显示为 `in use`。
补偿曲线的列表高度固定为 `CATALOG_HEIGHT`（三行，占两个导航格），SOFA 列表占满页面余下的高度，超出部分就地滚动。设置页够宽时一行放两个文件。封顶之后选中行可能落在视口外，因此列表记住上一次滚到的行，仅在选中项变化时滚动一次——滚轮不会被每帧拉回，而「Save as…」这种由导入而非点击改变选中的情况也能滚到新文件。
`SpatialOutputController::active_sofa` 仅在原生输出已成功初始化时返回路径；热切换失败仍返回先前生效的路径。
仅保存或选中 SOFA、输出初始化尚未完成、系统空间音频模式和内置 SADIE II D1 均不会把文件标为正在使用。
`active_hptf` 使用最后成功准备的配置身份；请求失败时恢复该配置及自动衰减策略，允许修正后重试。它是同一套语义，再多一道：补偿是渐进换入的，只有渲染器回显的 `applied_revision` 等于播放器送出的 revision 才算生效，所以选中之后、音频回调取用之前会短暂显示为未运行。系统空间音频和 Windows 对象直通不生成本侧的两声道，永远不会有 `in use`。
使用状态从输出实时派生，刷新文件夹不会清除它；持久化索引仍只记录扫描状态，不把过去的加载成功当作本次启用证明。

`--check-install --data-dir PATH` 验证真实多列表库和设置的关闭/重开，并初始化 MacinRender 空输出会话，不打开音频设备。`--smoke-test --data-dir PATH` 显示真实场景窗口后自动退出；两者都要求显式隔离目录。eframe 存档明确指向该目录内的 `app.ron` 文件。

## 房间包

从 HRTF 页导入 `room.json` 后，一份房间包占用 `rooms/` 下的一个子目录。后台按清单复制滤波器、校准文件及附带的默认 HRIR，保留组件间的相对路径。带有大小和 SHA-256 的组件逐一校验，整包就绪后一次重命名到目标目录。不同版本可以并存。旧设置保存的外部路径仍可使用，重新导入即可在此建立副本。

## 封面缩略图

`covers/<SHA-256>-<边长>.jpg` 是可重建的缓存，删掉整个目录后下次启动按需重建。键是原始封面字节的 SHA-256，
同一张封面的曲目共用一组文件。边长 64、256、512 三档（物理像素），分别给列表行、来源卡和以后的专辑页；
只缩小不放大，非正方形的封面居中完整保留，四周用同一张图放大、模糊后铺满（移植自香农的 `cover.rs`）。
封面先取 MP4 内嵌的 `covr`，再取同目录的 `cover` / `folder` / `front` / `album` 图片，遇到损坏的图片会继续尝试下一张，与歌词视图的规则相同；
原始数据上限 24 MiB、边长 8192 px。每个文件经同目录临时文件写完后再改名，读取方不会看到半张图。

缩略图由 `library-scan` 线程写入，界面经 `cover-textures` 线程读取，只为可见的行上传纹理，最多保留 256 张，
超出时丢掉最久没画过的。重建缩略图时，即使列表先读到了缺失的图片，写入完成后也会按图片键重试，无需重启。

## 皮肤

`Visual settings → Listener skin` 的导入会在后台验证 PNG 格式、64×64 / 64×32 尺寸和 1 MiB 文件上限，
成功后原子复制到 `skins/<SHA-256>.png`。相同内容复用，不同内容互不覆盖；重命名或移动外部原图
不影响已导入皮肤。`settings.json` 中的 `skins` 保存导入列表、当前选择和每张皮肤的可选体型覆盖，
沿用设置工作线程、备份和损坏保护；旧设置缺少该字段时显示默认角色。
加载失败保留当前角色和已保存列表，在视觉设置中显示具体错误，可重新导入恢复文件或选择默认角色。
