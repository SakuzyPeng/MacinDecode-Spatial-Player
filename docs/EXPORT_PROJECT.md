# 用 JSON 编排离线视频

一个工程描述一首歌和一个输出文件。可以从同一条时间轴导出整曲，也可以只取十几秒检查推镜、转头和换句。当前入口是命令行，播放器里的预览和手动操作沿用原流程。

## 先跑一个短例

在支持视频导出的机器上按[构建说明](../README.md#从源码构建)准备解码与渲染依赖。在仓库根目录运行以下命令。已编译的实验版可直接把 `player` 设成可执行文件的路径。

```sh
cargo build --locked --release --features master-export -p macindecode-spatial-player
player="${CARGO_TARGET_DIR:-target}/release/macindecode-spatial-player"
"$player" --check-project docs/examples/dual.json
"$player" --snapshot-project docs/examples/dual.json --at 00:00,00:01.500 --out-dir snapshots
"$player" --export-project docs/examples/dual.json
"$player" --remux-audio docs/examples/dual.json --video docs/examples/dual.mp4 --output docs/examples/dual-remuxed.mp4
```

[短例](examples/dual.json)使用仓库内 3.072 秒的 E-AC-3 JOC 测试素材和[示意字幕](examples/cues.lrc)。输出为 `docs/examples/dual.mp4`，共 185 帧。第一条音轨为 24-bit 双耳 FLAC（默认播放），第二条直封原音频。视频使用 Dolby Vision 8.4。再次运行前请给 `output.path` 换个新文件名，或先移走上一次的输出。

- `--check-project FILE.json` 检查语法、路径、时间轴、音源布局和输出范围，报告采样率、帧数和音轨模式，并在存在常见配置风险（如双轨 FLAC 未排在 `0:a:0` 或外景段开启双耳头追）时打印提醒。紧凑母版会扫描整曲声床。此命令不会打开 GPU 或编码器，无法替代一次短片试导。
- `--snapshot-project FILE.json [--at MM:SS[,...]] --out-dir DIR` 跳过音频渲染与视频编码，按原曲时间将 GPU 合成帧保存为 PNG，方便核对构图、字幕与清晰度。`--at` 可多次指定，省略时抽取 `00:00` 和时间轴全部 cue 点。每个时间点取该时刻或之后的第一帧，若已进入末帧则取末帧。允许工程的 `output.path` 已存在。若任一目标 PNG 已存在，整批快照会在渲染前停止。重新抽帧请换用新目录或移走同名图片。
- `--export-project FILE.json` 完成同样的检查后开始渲染。支持的硬件与视频格式见[导出说明](../README.md#导出对象视图)。导出只读取工程、素材和指定配置，输出目录须已存在。检查和导出都会拒绝已存在的目标文件。
- `--remux-audio FILE.json --video EXISTING.mp4 [--output OUT.mp4]` 跳过 GPU 与视频编码，逐字节保留已有 `.mp4` / `.mov` 的第 1 轨视频（含 HEVC / Dolby Vision 8.4 RPU / ProRes），保留时间码等非音频轨道。按工程配置重新渲染或拼接双耳音轨、封装原音轨。`video_only` 会移除所有音轨。换轨不读取封面、歌词或字幕文件，仍会检查音源、音频范围和拼接文件。
  - 加入音轨时请使用为同一选段导出的视频。程序会在渲染前检查视频轨的呈现时间，允许末帧取整。视频须从零开始，不支持前置空白或复杂编辑列表。时长相同的不同选段仍需自行确认起点。
  - `--output` 可选，省略时写入工程中的 `output.path`。目标文件须尚未存在，扩展名须与 `--video` 和工程容器一致。
- `--project-schema` 将当前构建的 JSON Schema 写到标准输出。也可直接用[仓库中的 Schema](export-project.schema.json)。编辑器通过 `"$schema"` 做补全和静态校验。播放器不下载 Schema，跨字段约束、实际时长和素材可用性以命令行检查为准。

## 复制工程后先改路径

[《Dead》母版模板](examples/Dead.json)使用 `master.adm.wav` 和同一版混音的 `Dead_v5_DEE71_1664K.m4a`。[发行文件试片](examples/media-clip.json)读取 `song.m4a`，截取原曲第 11 到 19 秒。替换为自己的媒体路径即可。移动工程时也请调整 `$schema` 的相对位置。

最小工程只需三个字段。下面的文件会把整曲导出为 1080p60 SDR 视频，附一条双耳 AAC 音轨。

```json
{
  "version": 1,
  "source": { "path": "music/song.m4a" },
  "output": { "path": "song.mp4" }
}
```

工程采用 UTF-8 JSON，上限 16 MiB。路径可写绝对路径，所有工程内的相对路径以 JSON 所在目录为基准。请不要写 shell 变量或 `~`。Windows 路径可用正斜杠或双反斜杠。

默认只用内置设置。要沿用播放器参数，可以在顶层写 `"inherit": "settings.json"`。优先顺序为工程显式值、指定文件、内置默认值。配置在启动时读取一次，保留原本的平台路径格式。复现同一次导出时，请留好当时的设置文件及其依赖的房间、HRIR 和耳机配置。

### 主素材与评论稿

| 字段 | 用途 |
| --- | --- |
| `source.path`、`source.kind` | `.wav`、`.bwf`、`.rf64` 和 `.bw64` 默认用 `adm`。其他扩展名用 `media`，走播放器的文件解码器。可显式指定类型。 |
| `source.companion` | 仅 ADM 使用。配套发行文件可提供封面及原音轨。整曲 `original` 或 `dual` 时必填。校验时长允许相差一个母版采样，仍需确认混音和起点一致。 |
| `source.cover` | 独立封面优先于内嵌封面。未指定时可从主媒体或 ADM 配套文件取图。显式要求展示封面却没有图像会报错。 |
| `source.lyrics` | LRC、LRCX、TTML 或纯文本歌词/评论稿，最多 4 MiB。沿用歌词的时间、换句、翻译和逐字效果。普通媒体可回退至内嵌歌词，ADM 不取配套文件的歌词。工程不搜索相邻同名文件。 |
| `source.lyrics_offset_ms` | 整数毫秒，正数使 `source.lyrics` 提前。与 LRC 自带偏移相加，只改变字幕时钟。 |
| `source.subtitles` | 可选的独立底部字幕/评论稿（同样支持 LRC、LRCX、TTML 或纯文本，最多 4 MiB）。可与 `source.lyrics` 同时使用，例如前墙 `screen` / `wall` 播放逐字原曲歌词，同时底部显示开场介绍或混音师评论轨。 |
| `source.subtitles_offset_ms` | 整数毫秒，正数使 `source.subtitles` 提前。仅作用于独立底部字幕。 |
| `source.title`、`source.artist` | 显式值覆盖内嵌信息。缺少标题时用主素材文件名。 |

ADM 适用范围见[母版说明](MASTER_EXPORT.md#支持范围)。编号是 ADM 原始轨号。AC-4、E-AC-3 和 APAC 按实际解码结果显示对象或声道。遇到 JOC 绑定失败，请检查命令行中的兼容声道提示。发行文件的对象序号不能用来核对母版轨号。

要在《Dead》上加入自己的评论，把 `"lyrics": "commentary.lrc"` 放在 `source` 中即可。按原曲时间写 `[00:44.00]` 这样的时间戳。未写评论稿时仍可检查上墙封面和机位。

### 使用 TTML 评论

将 `source.lyrics` 设为 `"commentary.ttml"`，与 LRC 共用 `lyrics_offset_ms` 和所有显示设置。下例中，第一句从原曲第 44 秒显示到第 46 秒，第二段高亮从第 44.9 秒开始。试片从 00:45 起片时会直接进入第二段。完整的[短例字幕](examples/cues.ttml)可以替换 [dual.json](examples/dual.json) 里的 `cues.lrc`。

```xml
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
  <body><div>
    <p begin="00:00:44.000" end="00:00:46.000">
      <span begin="0s" dur="900ms">镜头向右</span><span begin="900ms" end="2s">，双耳开始跟随</span>
      <span ttm:role="x-translation" xml:lang="en">Head tracking fades in.</span>
    </p>
  </div></body>
</tt>
```

- 一条 `p` 对应一行。用 `begin`、`end` 或 `dur` 设置时间。给 `span` 写时间并打开 `scene.karaoke` 可逐字或逐词高亮。无时间信息的文档按纯文本浏览。
- [TTML 媒体时间](https://www.w3.org/TR/ttml2/#timing)支持时分秒、非丢帧时间码以及 `h`、`m`、`s`、`ms`、`f`、`t`。默认子级从父元素起点计时，`timeContainer="seq"` 从前一项结束时计时。帧和 tick 按文档的帧率、倍率、子帧率及 tick 率换算，与视频导出帧率无关。
- [Apple 风格歌词](https://help.apple.com/itc/videoaudioassetguide/en.lproj/itcd7579a252.html)的时钟、简写 `MM:SS.sss` 和无单位秒数按原曲绝对时间读。未标明格式时，如果一组时钟起点都在父区间内，但按相对时间会丢词，也按绝对时间读。需要明确表达相对时间时，建议用 `s` 或 `ms`。
- `ttm:role="x-translation"`、同起点译文和按 `itunes:key` 引用的译文可进入第二行。罗马音、背景声部也共用这行。一个时刻只高亮一条主句，下一句开始时结束前一句。换行符 `br` 在同一行内转为空格。
- 使用现有字幕、屏幕、歌词墙或整页样式。暂不还原 TTML 的字体、定位、分区或特效，也不单独封装字幕轨。请用 UTF-8 保存，XML 中的 `&` 要写成 `&amp;`。解析失败时用 `--check-project` 查看具体位置。

## 时间轴和试片

`output.start`、`output.end` 和 `timeline[].at` 均指原曲绝对时间，格式为 `MM:SS` 或 `MM:SS.sss`。分钟允许 1 至 5 位，秒为 00 至 59，秒的小数部分允许 1 至 3 位。时间戳取到最近的原曲采样。输出包含入点，排除出点。省略入点从头开始，省略出点一直到末尾。

只要给出任一端点就算试片，即使范围恰好覆盖全曲。显式 `audio.mode` 只能用 `video_only` 或 `binaural`。只从配置继承了原轨或双轨时，试片自动改用双耳。制作整曲双轨时应同时去掉 `start`、`end` 并设 `"mode": "dual"`。

下面的动作在第 10 秒开始。镜头向右推入，人物一直向左看。第 11 秒的镜头刚好走到一半，双耳朝左 30°。第 12 秒双耳朝左 60°。可用[发行文件试片](examples/media-clip.json)从第 11 秒直接起片。

```json
{
  "timeline": [
    { "at": "00:00", "camera": { "view": "back" }, "head": { "yaw": 60 } },
    {
      "at": "00:10.000",
      "camera": { "view": "listener", "yaw": -35, "duration": 2, "easing": "linear" },
      "binaural": { "follow": 1, "duration": 2, "easing": "linear" }
    }
  ]
}
```

- 时间点按原曲顺序排列。每个时间点至少包含 `camera`、`head`、`binaural`、`scene` 中的一项，各自可写 `duration` 和 `easing`。同一时刻可分行给不同属性写不同时长。同一属性在同一时刻重复指定会报错。
- `duration` 的单位是秒，`0` 表示直接切换。零时刻的动作默认直接生效。后续普通镜头默认 0.22 秒，出入第一人称 0.55 秒，房间 1.6 秒，单独坐站 0.72 秒，封面和歌词布局 0.62 秒。头部和跟随默认直接切换。标签与轨迹始终在动作开始时切换。
- 支持 `linear`、`ease_in`、`ease_out`、`ease_in_out`、`sine`、`smootherstep`。默认普通轨道使用 `ease_in_out`，出入第一人称和歌词布局使用 `smootherstep`。房间与坐站进度默认线性推进，内部各阶段沿用播放器的缓动。
- 新动作从该属性当时的值接续。试片保留入点之前的事件、音频历史及出点之后的目标。短片只改变输出范围。归一化和 HDR 分析按实际导出范围测量，所以不同选段的最终响度和 HDR 元数据可以不同。

### 镜头、头部和听音方向

| 属性 | 含义 |
| --- | --- |
| `camera.view` | `iso`、`top`、`back`、`front`、`side` 为外部预设。`listener` 推入第一人称。`exterior` 回到离开时的外部机位。 |
| `azimuth`、`elevation` | 外部方位角、俯角，单位为度。方位 0° 看向听者背部，180° 看向正面。俯角范围 ±89°。 |
| `height`、`fit`、`target` | 外景取景高度 0.35 至 6，越小越近；或设 `fit: true` 按当前段机位、房间开关与底部字幕区自动求解满幅高度（与显式 `height` 互斥）。目标 `[x,y,z]` 为世界坐标，每轴在 −2 到 2 之间。写在进出第一人称的动作中时，也用于调整外景端点。 |
| `yaw`、`pitch`、`roll`、`fov` | 第一人称左右、上下、侧倾和视场角。正值依次向左、向上、向右肩。`pitch` 限 ±85°，`fov` 为 45° 至 115°。 |
| `motion` | `static` 定住，`pan` 用 `duration` 走向目标角度或构图，`orbit` 持续环绕，`sway` 周期摆动。设定视角或运动模式会接管两个角度。仅修改一个轴时保留另一个轴的运动。平移、变焦不会重启环绕。 |
| `period`、`clockwise`、`orbit_pitch`、`sway` | 周期单位为秒。环绕默认 44 秒一圈，默认顺时针，`orbit_pitch` 是纵向幅度。摆动用 `sway: [水平角幅度, 垂直角幅度]`，其纵向周期是水平的两倍。两点转向走短弧，完整一圈请用 `orbit`。 |
| `head` | 独立的 `yaw`、`pitch`、`roll`，正方向同第一人称。驱动人物和头部固定对象，初始三轴为零。可在不同时间单独更新任一轴。 |
| `binaural.follow` | 0 到 1 的连续数值，默认 0。0 固定正前方，1 完全跟随，中间值按比例缩放展开后的三轴角度。只影响双耳朝向，不改变镜头、音量或直封原轨。 |

`head.yaw`、`head.roll` 在 ±180° 内取就近的转向，超出这个区间可显式写连续角度。例如 179° 到 −179° 会按 179° 到 181° 处理，50% 跟随时从 89.5° 连续到 90.5°。声音按输入音频块中点更新姿态，画面按视频帧对应的原曲采样更新。即使正在显示整页评论，镜头和双耳仍按原曲时钟推进。

### 房间、人物和评论

`scene` 设初始画面。以下六项也能在 `timeline[].scene` 中随时间修改。

| 字段 | 值与行为 |
| --- | --- |
| `room` | 布尔值。展示房间时展开空间、升起墙体，隐藏时回到对象坐标框。 |
| `posture` | `auto` 默认随房间落座。`standing` 和 `seated` 可单独覆盖，再写 `auto` 恢复。坐站不移动听音原点或第一人称机位。 |
| `lyrics` | `off` 关闭，`subtitles` 底部字幕，`screen` 屏幕，`wall` 歌词墙，`page` 整页。无文字也无可用版面封面时自动收起。 |
| `subtitles` | 布尔值。开关独立底部字幕轨（`source.subtitles`），切换时平滑淡入淡出。提供 `source.subtitles` 时默认开启；与 `source.lyrics` 共用时主歌词默认放入 `screen`，进入 `page` 整页时自动退让。不可与 `lyrics: "subtitles"` 同时占用底部槽位。 |
| `cover` | `off` 隐藏，`badge` 角标，`wall` 封面上墙并配字幕，`screen` 放在屏幕，`layout` 随当前布局。封面与评论共用前墙。两项同时指定时，`lyrics` 决定最终布局。 |
| `labels`、`trails` | 布尔值。分别控制编号和轨迹。关闭轨迹也关闭地面标记。 |

以下设置只放在顶层 `scene` 中。

- `palette` 可选 `classic`、`compact`、`amber`。后两种依赖 ADM 名称，扫描整曲后隐藏全程静音的全频 BED 声道，保留每个对象和原始编号。详见[紧凑配色](MASTER_EXPORT.md#密集对象试片)。
- `projection` 可选 `perspective` 或 `orthographic`。`auto_fit` 可选 `false`/`"off"`、`true`/`"global"`（按整曲外景取样统一放宽视野，保留相对缩放）或 `"per_cue"`（按每个外景分段独立求解满幅高度，自动扣除底部字幕占位并区分房间开关，在镜头或场景切换时平滑过渡；任一段写显式 `height` 或 `fit: false` 即可覆盖）。`fit_margin` 调节自动取景留白倍率（默认 `1.05`，范围 `1.0` 至 `1.5`）。紧凑配色未手动指定 `height`、`fit` 或 `target` 时默认使用 `global`。
- `meters` 是电平面板，`db` 是对象读数，`plan` 是第一人称小地图，`hud` 是信息叠层。`readout` 可用 `fast` 或 `momentary`。电平面板最多容纳 22 路全频元素。母版按 9 路全频 BED 加对象数计算，超过容量请设 `"meters": false`。标注和小地图支持母版的所有分组。
- `fade_for_lyrics` 控制遮挡嵌入式歌词或封面时的淡化。`hide_objects` 控制嵌入式显示时隐藏对象。工程不随静音淡出对象。《Dead》模板也关闭了前述两项。
- `pixel`、`dark_screen`、`karaoke` 分别控制像素风格、深色屏幕和逐字高亮。`translation` 可用 `all`、`current`、`none`、`only`。`effect` 可用 `cut`、`type`、`wipe`、`glitch`、`dissolve`、`slide`；`subtitles_effect` 可单独为 `source.subtitles` 覆盖换句效果。

## 画面与声音设置

**视频。** `output.path` 的扩展名决定容器和编码器。`.mp4` 使用 HEVC Main 10，`.mov` 使用 ProRes 422。`video.hdr` 为 `true` 时，前者做 Dolby Vision 8.4 分析并写入动态元数据，后者输出 HLG。其余情况为 Rec.709 SDR。

| `video` 字段 | 可选值 |
| --- | --- |
| `size` | `[1920,1080]`、`[2560,1440]`、`[3840,2160]`、`[1080,1080]`、`[1440,1440]`、`[1080,1920]` |
| `fps`、`samples` | 30、60、120 fps。MSAA 为 4 或 8，需 GPU 支持。 |
| `quality`、`software` | HEVC 质量为 `standard`、`high` 或 `archival`。`software: true` 选用本机含 10-bit libx265 的 FFmpeg，仍需 GPU 绘制场景。 |
| `peak` | HDR 峰值为 400、600 或 1000 尼特。 |
| `levels` | `lyrics`、`artwork`、`stage`、`panel` 取 50 至 203 尼特。`linked` 开启时面板跟随场景纸白。`sung`、`objects`、`trails`、`tips` 取 80 至 1000 尼特，渲染时受峰值限制。`rolloff` 为 `hue` 或 `luminance`。 |

**音轨。** `audio.mode` 可选 `video_only`、`binaural`、`original`、`dual`。双轨的 `first` 和 `default` 各自指定 `original` 或 `binaural`（面向同时识别 24-bit FLAC 与空间音频的流媒体投稿时，推荐保持 `"first": "binaural"` 让 24-bit FLAC 位于第 1 音轨 `0:a:0`）。`alternate_group` 默认为 `true`，将两条音轨归入互斥组（Alternate Group 1）并只启用 `default` 轨、禁用另一轨以防本地播放器叠播；设为 `false` 则取消互斥组并将两条音轨全部标为启用，供跳过禁用音轨的平台转码管线识别。`codec` 仅控制双耳轨，MP4 支持 `aac`、`alac`、`flac`，MOV 支持 `aac`、`alac`。`normalize` 只对双耳做响度归一化。`headphones` 启用时需要继承带有效耳机补偿文件的设置。`audio.binaural_splices` 可传入一组外部双声道 PCM/浮点 WAV（`path`、`at`、可选 `gain_db` 与内部边界余弦淡入淡出 `fade_ms`），在响度测量、编码与双轨封装前按原曲时间无损替换对应区间的渲染双耳音轨。

**整曲固定声学。** `audio.renderer` 可选 `saf_hrtf` 或 `room`。前者可用 `audio.sofa` 指定 HRTF，后者可在 `audio.room` 内填写以下字段。只写 `audio.room` 也会选择房间渲染器。时间轴的 `scene.room` 只控制画面。

- `manifest` 指向房间描述文件，`hrir` 指向个人 HRIR。省略时沿用继承或内置数据。`quality` 取 `light` 或 `realtime`。
- `early_db`、`late_db` 为 −30 至 +6 dB 的整数。`mute_early`、`mute_late` 可分别静音早期反射和晚期混响。
- `input` 取 `direct`、`7.1.4`、`9.1.6`、`22.2`。直接渲染可设 `metres_per_unit`，范围 0.01 至 100。虚拟扬声器使用自动比例。

## 《Dead》检查点与常见问题

| 原曲时间 | 可以检查什么 |
| --- | --- |
| 00:00 至 00:44 | 琥珀色对象围绕已落座的听者，镜头连续转完一圈。00:41.500 听者开始左转，双耳仍朝前。 |
| 00:44 至 00:46 | 镜头向右推入，双耳逐渐跟随左转的头部。00:45 恰好是半程。 |
| 00:49 至 00:56 | 拉回外景，收起房间，封面移到角落。房间再次展开时先站立，随后落座。 |
| 00:56 至 01:04 | 切换墙面和整页布局，再回到带上墙封面的外景。未附评论稿时只呈现封面与曲目信息。 |

- **检查失败。** `timeline[2]` 表示第 3 个时间点。先核对拼写、目标机位和字段范围。动作起点须早于原曲末尾。若结束时间因向上取整越界，省略 `output.end` 即可取到最后一个采样。
- **只想试一个转场。** 复制工程，给 `output` 写入新的文件名以及 `"start": "00:45", "end": "01:04"`，把 `audio.mode` 改为 `binaural` 或 `video_only`。保留原有时间轴。只需试画面时，若已有独立封面，也可去掉 `source.companion`。
- **双轨失败。** 检查有无起止时间、配套文件是否同版、容器是否保留完整音轨。视频末帧向上取整，允许视频比声音长不到一帧。原轨绕过双耳和归一化。
- **找不到命令或运行库。** 确认构建启用了 `master-export`。移动独立可执行文件时，请把与构建匹配的 `video-export` 运行库目录一起放在旁边。普通安装版未必包含这个实验入口。
