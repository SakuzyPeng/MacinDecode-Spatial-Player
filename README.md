# MacinDecode Spatial Player

**简体中文** · [English](README.en.md)

一个用来**打开、查看和播放 AC-4、APAC 与 E-AC-3 空间音频文件**的桌面应用。AC-4 和 APAC 使用项目自有解码器，E-AC-3 使用随包启用的实验性第三方解码器 OpenJOC。解码出的音频对象可以送到系统空间音频或耳机双耳渲染，
也会实时画在窗口中央的三维场景里。

本项目原名 **MacinDecode AC-4 Player**；支持 APAC 之后不再只播 AC-4，因此改名。旧版的播放列表和设置会在
第一次启动时自动带过来，见[从旧版升级](#从-macindecode-ac-4-player-升级)。

![空间视图示意：橙色音频对象围绕听者盘旋，留下渐淡的位置轨迹。](assets/readme/spatial-orbit.svg)

> 它不是通用音乐播放器：处理 AC-4 / APAC / E-AC-3 的 `.m4a`、`.mp4`，裸 `.ac4`、`.ec3`、`.eac3` 和 APAC `.caf`，不播放 MP3、AAC、FLAC。

本文只讲安装、上手和构建。**窗口里每样东西读的是什么、每个设置项做什么，见[用户手册](docs/MANUAL.md)**（[English](docs/MANUAL.en.md)）。

## 目录

- [能用它做什么](#能用它做什么)
- [获取应用](#获取应用)
- [上手五步](#上手五步)
- [播放模式怎么选](#播放模式怎么选)
- [平台支持](#平台支持)
- [Windows 空间音频的前提](#windows-空间音频的前提)
- [常见问题](#常见问题)
- [已知限制](#已知限制)
- [从源码构建](#从源码构建)
- [解码与渲染组件](#解码与渲染组件)
- [文档](#文档)
- [许可证](#许可证)

默认构建支持[内置 PoseBridge BLE／USB 头追和设备管理](docs/MANUAL.md#posebridge-传感器)，也可接收外部追踪器发来的 [OSC `/ypr`](docs/MANUAL.md#osc-头追)。

## 能用它做什么

- **播放 AC-4 沉浸声和 APAC 多声道**：Windows 走空间音频对象直通，macOS 走系统空间音频，两个平台都可以改用软件双耳（普通耳机即可）。
- **看清文件里有什么**：容器、节目、对象数量、低频声道、码率等信息，不播放也能看。
- **按专辑、歌曲、艺人浏览曲库**：读文件里的标签与封面，合辑、分碟专辑、同名专辑按规则归组；每个文件独立一行，方便比较不同版本、批量加入歌单和管理拷贝。
- **编辑信息与收藏**：标签写错或缺失时在播放器里改，修改只存在曲库里，不改动音频文件；歌曲、专辑和艺人可以收藏。文件改名、移动后，修改与收藏都还在。详见[用户手册](docs/MANUAL.md#编辑信息)。
- **管理多个播放列表**：新建、改名、排序、拖拽、跨列表复制或移动；关掉再打开会回到上次那首歌和断点，并保持暂停。
- **实时三维场景**：每个音频对象在空间中的位置随播放推进移动，可以任意角度观察。
  动态对象和 0 号 LFE 的表带与三维读数统一跟随 dBFS / LUFS-M 单位按钮。
- **出问题时能查**：舞台的诊断页签显示缓冲、解码和输出状态，可以一键复制，帮你判断是文件的问题还是设备的问题。
- **自带一段演示曲目**：专辑页的 **内置演示** 一格即可播放，不需要任何文件——AC-4 沉浸声素材本来就不好找。
  默认循环，可暂停或选择只播一次；停止后恢复原文件的断点并保持暂停。
  它是实时合成的，不经过解码器，所以能验证输出链路但验证不了解码；详见
  [用户手册](docs/MANUAL.md#内置演示曲目)。
- **中英文界面**默认跟随系统，也可切换为英文或简体中文。切换立即生效，无需重启，见[界面语言](docs/MANUAL.md#界面语言)。

支持 AC-4 / APAC / E-AC-3 的普通 MP4/M4A、裸 AC-4、裸 E-AC-3 和 APAC CAF。AC-4 支持 **Full A-JOC** 对象、Core 支持的立体声、5.1、5.1.4 原生声道床，以及 IMS 的兼容双声道。
APAC 支持单声道、立体声、5.1、7.1、7.1.4、9.1.6、22.2，以及按帧精确跳转；HOA 暂不播放。
系统空间音频按输入自动选择声道布局。22.2 输入直接送 22.2，macOS 上两路 LFE 各走自己的声道。详见[操作手册](docs/MANUAL.md#apac-多声道)。

**E-AC-3（实验性第三方）** 使用 [OpenJOC 分支](https://github.com/SakuzyPeng/OpenJOC/tree/ae8edb718308513eb520af114bfccf0ee23f2597)。播放状态和轨道详情显示实际模式。支持绑定的 48 kHz JOC 播放重建对象和独立 LFE。播放器对两类已知码流放宽对象绑定检查。一类是 OAMD 含有指定的不透明 `warp=3` 修剪元素，且载体偏差项是 OpenJOC 兼容配置偏差项的真子集。另一类是带 1,312 样本 OAMD 偏移的旧版 Flat 7.1 码流，播放器按偏移将对象更新调度到当前或下一个访问单元。详情中的 **Object binding** 会标明这类绑定，并说明重建 PCM 行与 OAMD 动态对象的对应关系尚未经 OpenJOC 验证。普通 E-AC-3 播放声道 PCM。若首个访问单元的 JOC 对象无法绑定，整轨使用独立子流 I0（通常为 5.1），详情会给出原因。中途解码失败会显示访问单元和时间。跳转时，声道和 I0 模式用目标前的一个访问单元恢复滤波器历史。JOC 对象模式遇到连续完整的对象更新时，也能直接从目标附近开始。遇到沿用旧混音系数或跨帧渐变的内容，播放器会从内存检查点恢复。首次跳到检查点尚未覆盖的位置可能需要较长时间。三种播放模式的含义见[用户手册](docs/MANUAL.md#e-ac-3实验性第三方)。

对象节目使用系统空间音频时，可在 **Speakers → Speaker renderer** 中选择 SAF VBAP 或 Triple Balance。两种渲染器都可在 **Speaker layout** 中选择 7.1.4、9.1.6 或 22.2。Windows 默认端点具备全部 17 路静态声道时，还可手选 8.1.4.4。默认仍为 7.1.4。LFE 与输入限制见[扬声器渲染算法](docs/MANUAL.md#扬声器渲染算法)。

## 歌词与封面

播放带歌词的曲目时，对象画框下方默认显示原文和译文。点击场景标题栏的 **Subtitles**，
可换成三维双行屏、整页歌词墙或独立歌词页。点击 **Panel** 在右侧调整外观和校时，也可以把 LRC、LRCX、[TTML](docs/examples/cues.ttml) 或纯文本歌词拖到舞台。
导出视频也能带上歌词与封面，详见[歌词与封面](docs/MANUAL.md#歌词与封面)。

## 导出对象视图

打开音频或内置 Demo，在场景顶栏选择 **Export Video…**。左侧可拖动镜头、缩放、预览运镜或设置片段起止时间，右侧的 **Scene**、**Color & HDR** 和 **Output** 分别控制构图、色彩和输出预设。导出在后台离线进行。请保持导出窗口打开，关闭窗口或点击底栏的 **Stop** 都会取消导出。

| 视频格式 | 色彩 | 可选双耳音轨 |
|---|---|---|
| MP4 · HEVC Main 10 | Rec.709 SDR 或 Dolby Vision 8.4 · HLG | AAC 320 kb/s、ALAC 24-bit、FLAC 24-bit |
| MOV · ProRes 422 | Rec.709 SDR 或 BT.2020 HLG | AAC 320 kb/s、ALAC 24-bit |

在 **Output → Audio track** 选择双耳立体声（**Binaural**）或纯视频（**Video only**）。整曲导出还可选择原曲直封（**Original**）或双轨（**Dual**）。双轨下可指定双耳和原曲各排第几轨，默认播放哪一轨可以单独设置。**Clip** 和内置 Demo 暂不提供原曲及双轨。

默认导出 MP4 SDR。选中 HDR 后可在 **Peak** 调整高光峰值。双耳音频沿用当前选择的 Room 或 SAF HRTF 设置，耳机 HpTF 默认关闭。HEVC 默认尝试系统硬编，也可选择本机带有 10-bit `libx265` 的 FFmpeg。安装包内含 GPAC 和 FFmpeg 动态库。源码构建会校验 GPAC 源码和预构建 FFmpeg SDK 的 SHA-256。[导出 SDK 与对应源码](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases/tag/video-export-sdk-ffmpeg-9.1-r3)

每个选项的说明见[用户手册](docs/MANUAL.md#导出对象视图)。

实验构建启用 `master-export` 后，可在命令行用 `--export-project` 读取 [JSON 工程](docs/EXPORT_PROJECT.md)。按原曲时间安排镜头、房间、坐姿、封面和评论，也能单独控制听者头部和双耳跟随强度。提供 [JSON Schema](docs/export-project.schema.json) 和[可直接运行的短例](docs/examples/dual.json)。

## 获取应用

请到 [GitHub Releases](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases) 查看可下载的版本和使用说明。
在对应版本页面下方的 **Assets** 中，按电脑选择安装包：

| 你的电脑 | 安装包 |
| --- | --- |
| Windows 11，Intel / AMD 64 位电脑（建议保持系统更新） | `.msi` |
| macOS 14 或更新版本，Apple 芯片 Mac（M1 及更新机型） | `.pkg` |

双击安装包，按提示完成安装。Windows 装到 `%LOCALAPPDATA%\Programs\MacinDecode Spatial Player`，
Mac 上的应用位于个人文件夹中的 **Applications（应用程序）**，即 `~/Applications`；都不需要管理员权限。

Windows 更新时直接运行新的 MSI 即可，无需先卸载；相同版本的不同构建也能覆盖安装。
再次打开同一份 MSI 可以修复或卸载。升级会保留播放列表、设置和已导入的 SOFA 文件。

### 从 MacinDecode AC-4 Player 升级

- **数据**：新版第一次启动时，如果还没有自己的数据目录，就把旧版的数据目录**整个复制**过来——播放列表、
  续播断点、设置、SOFA、耳机补偿曲线和皮肤都在。旧目录原样保留作备份，里面会多一份 `MOVED.txt` 说明去向；
  确认新版一切正常后可以自行删除。复制前旧版必须已经退出，否则新版会提示先关掉它。
- **Windows**：直接运行新的 MSI，会替换掉旧版（安装目录、开始菜单快捷方式一起换成新名字），不必先卸载。
- **macOS**：新版装成 `~/Applications/MacinDecode Spatial Player.app`，旧的 `MacinDecode AC-4 Player.app`
  不会被自动删除，手动移到废纸篓即可。新应用的标识不同，系统会重新询问蓝牙、运动传感器等权限。

预览版安装包尚未正式签名，系统可能提示无法验证开发者。请确认下载来源是本仓库的发布页面。
普通使用只需下载 `.msi` 或 `.pkg`，其余校验和、构建信息附件无需安装。也可以按
[从源码构建](#从源码构建) 自行编译。

## 上手五步

1. 启动应用。手边没有 AC-4 / APAC 文件？先点专辑页的 **内置演示** 一格，立刻就有东西可看可听。
2. 专辑页的 **添加文件夹…** 把整个文件夹加进曲库，或在 **播放列表** 页点 **添加文件**，也可以直接把文件拖进窗口。
3. 左侧导航栏在专辑、歌曲、艺人、播放列表和搜索之间切换。曲目表里**单击**选中，**双击**从这一首开始播放。
   右键选择 **下一首播放**，就能把所选歌曲排在当前歌曲之后。也可以直接拖动[播放队列](docs/MANUAL.md#播放队列)中的歌曲调整顺序。
   播放列表页的 **新建播放列表** 和 **管理播放列表** 用来新建、改名、排序和删除列表。
4. **设置** 页选择播放模式，播放条右侧的设备一格选择输出设备。
5. 按空格播放或暂停，用 `J` 和 `L` 后退或前进 5 秒，也可点播放条的 **−5** 和 **+5**。按键可以在 **设置 → 快捷键** 里[修改](docs/MANUAL.md#快捷键)。
   点左侧的缩略图进入**舞台**，查看三维场景。
   macOS 和 Windows 也支持[耳机和系统媒体控制](docs/MANUAL.md#系统媒体控制)。

**响度归一化** 默认关闭。在播放条的 **响度** 一行选 **等待** 可等整曲测完再播放，选 **快速** 可先听，测完后平滑调到目标电平。
两种模式都以 −18 LUFS 为目标，按输出配置保存测量结果。也可以在 **管理播放列表 → 测量响度** 提前测完整张列表。[了解测量路径与首次播放等待时间](docs/MANUAL.md#响度归一化)

在**舞台**页的三维场景中拖动可旋转视角，松手后视角保持不变。`Shift` + 拖动平移，滚轮缩放。
场景工具栏里的 `ISO` / `TOP` / `BACK` / `SIDE` 可切换预设视角，`RESET` 恢复默认视角，`ORTHO` / `PERSP` 切换正交/透视投影；放不下时它们在 **...** 菜单里。
`POV`（听者）从听者的位置看出去。使用头追时，镜头跟随头部，拖动只调整视角。手动模式下画面和声音一起转，松手保持朝向。[听者视角](docs/MANUAL.md#听者视角)
场景一次最多画 22 个对象，超出时左下角会说明还有多少没画出来。

在 **设置 → 视觉与舞台** 中可以单独开关**动态足迹与轨迹（LVL）**和**电平铭牌**。
默认情况下，足迹内芯和轨迹点随电平缩放，方块上方隐藏数字。元素标签和持续静音淡出默认开启，右侧电平表默认关闭。
播放器会记住各项选择。足迹、铭牌和电平表的读法见
[用户手册 → Visual settings](docs/MANUAL.md#visual-settings)。

在舞台页点 **队列**、**码流详情** 或 **诊断**，即可在左栏切歌或查看信息。再点一次或按 `Esc` 回到大封面。
码流详情也能从左栏右上角弹出为独立窗口。播放列表页的 **码流详情** 直接打开所选文件的详情窗口。

## 播放模式怎么选

在 **设置** 页里切换。选错了也不要紧——切换是热生效的，不会中断当前这首歌的解码。

![三条播放链路：Windows 对象直通把动态对象交给系统空间声音；系统空间音频先渲染成多声道床再交给系统；软件双耳在播放器内部完成 HRTF、耳机补偿和限幅，最后才输出两声道。](assets/readme/playback-paths.svg)

| 模式 | 可用平台 | 说明 |
| --- | --- | --- |
| **Automatic**（默认） | 全部 | Windows 用对象直通，macOS 用系统空间音频 |
| **Windows object passthrough** | Windows | 把对象或离散声道交给 Windows 空间声音。动态对象额度不足时，离散声道自动使用设备提供的静态扬声器位置 |
| **System spatial audio** | macOS / Windows | 离散声道按输入布局交给系统空间化。对象节目按设置渲染成扬声器床。默认 7.1.4、SAF VBAP，可改用 Triple Balance |
| **Software binaural** | macOS / Windows | SAF HRTF 默认使用 SADIE II D1，也可选择个人 SOFA。Room 使用内置平衡参考监听室 v1，也可导入自选房间包。对象可以直接在房间里发声，也可以先混到 7.1.4、9.1.6 或 22.2 虚拟扬声器。输入采样率与房间不同时会自动重采样。 |

**不确定选哪个？** 想先确认文件本身能播，切到 **Software binaural**——它只需要一副普通耳机，不依赖系统设置，
也不依赖设备能提供多少对象槽位。Windows 对象直通对设备有硬性要求，见[下一节](#windows-空间音频的前提)。

床布局、扬声器渲染算法与 22.2 的 LFE 处理、macOS 控制中心的杜比全景声标签、自定义 HRTF（SOFA）、耳机补偿（HpTF）的
Bass / Tilt 与逐段核对、逐对象头追与听者朝向，都在
[用户手册 → 播放模式](docs/MANUAL.md#播放模式)。

## 平台支持

| | Windows 11（x64，推荐） | macOS 14+（Apple Silicon） | Linux |
| --- | --- | --- | --- |
| 查看文件信息 | ✅ | ✅ | ✅ |
| 解码 | ✅ | ✅ | ✅ |
| 播放 | 对象直通 / 系统空间音频 / 软件双耳 | 系统空间音频 / 软件双耳 | ❌ |
| 三维场景 | ✅ | ✅ | ✅（按真实时间轴推进的静音预览） |
| 头部追踪 | OSC、PoseBridge BLE/USB 或手动 | OSC、PoseBridge BLE/USB、AirPods（正式 `.app`）或手动 | — |

建议保持 Windows 11 更新，以获得更完整的空间音频支持。Windows 10 的空间音频限制见下一节。

解码在三个平台上都可用；Windows 与 macOS 之外没有播放输出，Linux 上得到的是可以看、可以检查、
可以看场景推进的静音预览。安装包只覆盖 Windows x64 与 Apple Silicon；Intel Mac 可以从源码构建，但未经验证。
应用使用 GPU 绘制场景（Windows 走 DX12），需要可用的显卡驱动。

## Windows 空间音频的前提

对象直通能播多少对象，取决于当前 Windows 空间声音格式能提供的**动态对象数量**：

- **AC-4 L3** 最多 16 个对象：Windows 10 的 Dolby Atmos 耳机或内置扬声器路径即可回放。
- **AC-4 L4** 需要 20 个对象：上述路径需要更新后的 Windows 11，较早版本只提供 16 个；
  Dolby Atmos 家庭影院（HDMI）路径在较早版本上也能提供 20 个。
- **离散声道**优先按每个主声道一个动态对象播放。额度不足时，播放器按设备提供的静态扬声器位置分配声道。
  以只提供 7.1.4 静态床的设备为例，APAC 7.1.4、9.1.6 和 22.2 可分别降到 0、4 和 11 个动态对象。
  使用静态主声道时整套布局保持固定，暂时停用播放器头追。LFE 始终单独处理。
- 使用 Dolby Atmos 需要安装 **Dolby Access** 并在 Windows 设置里启用对应的空间声音格式。
  Windows Spatial Audio API 本身并不强制使用 Dolby Atmos。

对象数量限制见 Microsoft 的
[Spatial Sound runtime resource limits](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/CoreAudio/spatial-sound.md#microsoft-spatial-sound-runtime-resource-implications)。
输出设备下拉框里灰掉的设备就是槽位不够的设备，把鼠标停在上面会说明还差多少。

## 常见问题

**为什么没有声音？**
先看舞台上的警告和 **诊断** 页签：如果显示解码失败，说明这个文件的 AC-4 形式或 APAC 布局（例如 HOA）暂不支持；如果显示输出不可用，
多半是播放模式与设备不匹配。Windows 对象直通要求设备提供足够的动态对象槽位（见上一节）；
想先确认文件本身能播，可以切到 **Software binaural**，它只需要一副普通耳机。

**进度条为什么是灰的？**
APAC 文件读出总时长后就可以拖动。后台会逐步建立检查点，第一次跳到尚未扫描的位置时，可能要稍等片刻才会出声。
AC-4 可以边建索引边播放。扫描结束并找到安全跳转点后，进度条就会启用。

**拖动进度条为什么没反应？**
拖动过程只是预览，松手才真正跳转，并保持你原来的播放/暂停状态。如果目标位置之前没有安全跳转点，
应用会拒绝这次跳转，当前播放不受影响。

**转头之后声音方向跟不上？**
先排除回放链路的延迟。虚拟声卡、虚拟混音软件和无线耳机都会引入额外缓冲。建议先用声卡直连有线耳机
作为对照，再逐一接入其他设备，就能区分是链路延迟还是头部追踪本身的响应。

**播放列表和设置存在哪里？**

- macOS：`~/Library/Application Support/com.macinrender.macindecode-spatial-player/`
- Windows：`%APPDATA%\com.macinrender.macindecode-spatial-player\data\`
- Linux：`${XDG_DATA_HOME:-~/.local/share}/com.macinrender.macindecode-spatial-player/`

里面是播放列表与曲库数据库（`library.sqlite3`，也存着你改过的歌曲信息和收藏）、设置（`settings.json`）、窗口状态（`app.ron`）、SOFA 文件（`sofa/`）、耳机补偿曲线（`hptf/`）、房间包（`rooms/`，每个包一个子目录）、已导入皮肤（`skins/`）和封面缩略图（`covers/`，可以删除，会自动重建）。
删掉整个目录就能恢复初始状态。加 `--data-dir <路径>` 启动可以使用独立的数据目录。
从 MacinDecode AC-4 Player 升级时，旧目录（名字里是 `macindecode-ac4-player`）会被复制到这里，见[从旧版升级](#从-macindecode-ac-4-player-升级)。

**升级后想退回之前的版本？**
旧版本打不开 v2 数据库。由 v1 升级时，播放器会在数据目录保留一份完整副本。在 **播放列表** 页打开 **管理播放列表**，
在 **v1 备份** 旁点 **打开所在文件夹**，记下选中的文件名。它可能是 `library.sqlite3.v1-backup`，也可能带有
`.2`、`.3` 等后缀。多次升级时请以窗口显示的文件名为准，编号大小不能说明备份先后。

退出播放器，把 `library.sqlite3` 以及同目录下可能存在的 `library.sqlite3-wal`、`library.sqlite3-shm` 一起移到别处保存。
把刚才确认的备份复制到原目录，副本命名为 `library.sqlite3`，再启动旧版本。备份只包含本次升级前的改动。
如果找不到对应的备份，请保留现有数据库。确认无需回退后可以删除备份。

**文件改名或移动之后怎么办？**
如果移动前已算好完整音轨的指纹，且新位置在曲库文件夹里（**设置 → 曲库文件夹 → 添加文件夹…**），
播放器会在扫描时核对音频，匹配唯一时自动接回所有播放列表。遇到多份拷贝时，**设置 → 曲库文件夹** 会请你决定。
分片 MP4 或来不及算完指纹就移走的文件无法自动重连。可以右键条目 → **Locate file…** 手动指向新位置，
该文件在所有播放列表里的引用都会一起更新。无法读取的条目不会被自动删除，可以随时重试。

**播放中改动了文件会怎样？**
播放期间检测到文件大小或修改时间变化会安全停止；把条目移除再重新添加即可继续。
播放过程中改名或删除文件不影响当前这首——应用使用已经打开的文件句柄。

## 已知限制

- **响度归一化默认关闭**。播放器不应用码流中的动态范围控制（DRC）、对白增强或额外降混。
  E-AC-3 的普通声道、JOC 对象和 I0 兼容回放都忽略对白归一化（`dialnorm`），保留混音中的对象增益。
- AC-4 播放取决于 Core 对该 presentation 的编码工具和布局的支持。IMS 使用兼容双声道播放。
- **APAC 的 HOA 暂不播放**，但可以查看信息。
- **APAC 的 BWE2 暂不解码**：APAC Core v0.4.0 的默认构建不含 BWE2 数值恢复（所需的 LSF 数值表不随源码分发），
  带活跃 BWE2 帧的文件解码时报 `bwe2-unavailable`。
- **Triple Balance** 带 LFE 或输出 22.2 时要求 48 kHz 输入，双 LFE 对象节目自动合并到一条低频总线，包括 22.2 输出。离散节目自动走声道直通。
- **跳转有前提**：MP4/M4A 需要容器同步样本加上解码器报告的 Full random access；裸 `.ac4` 需要同步帧范围
  加上 Full random access。
- 裸 `.ac4` 在中途改变采样率会安全停止并报错，不跨采样率推测时间线。
- MP4 `moov` 元数据上限 64 MiB，单个 packet 上限约 16 MiB，超出会明确报错。
- 三维场景一次最多绘制 22 个对象。
- 空间效果最终取决于文件内容、系统设置和输出设备能力；软件双耳则支持任何普通立体声设备。

## 从源码构建

### 需要准备

- **Rust 1.98**——`rust-toolchain.toml` 已锁定版本，rustup 会自动安装。
- **Python 3.11+**——用于准备构建输入（Windows 上的 MSI 检查需要 3.12）。
- **CMake 和 C++20 工具链**——仅 macOS/Windows 需要：Cargo 会调用 CMake 编译 MacinRender 和 GPAC 的 C/C++ 部分；Linux 不需要。
- **网络**——构建脚本下载并校验 Noto Sans CJK 和 Fusion Pixel。离线构建可用
  `MACINDECODE_UI_FONT_PATH` 和 `MACINDECODE_PIXEL_FONT_ARCHIVE` 指定[本地字体文件](assets/fonts/README.md)。

### 三种构建规模

| 构建 | 命令 | 需要规范表 | 需要 C++ 工具链 |
| --- | --- | --- | --- |
| 只做检查 | `cargo run --no-default-features` | ❌ | ❌ |
| 解码 + 场景预览 + Windows 对象直通 | `cargo run --no-default-features --features decode` | ✅ | ❌ |
| 完整功能（默认） | `cargo run` | ✅ | ✅（macOS/Windows） |

“规范表”指从官方 ETSI TS 103 190 规范在本地生成的三份表格。**所有平台都需要**——这是构建输入，
不是平台限制；本仓库不会提交或分发这些文件。

### 准备构建输入（做一次即可）

```sh
python scripts/prepare_inputs.py
```

它按 `Cargo.toml` 里锁定的提交检出
[MacinDecode-AC4-Core](https://github.com/SakuzyPeng/MacinDecode-AC4-Core) 并生成规范表，另按
`crates/macinrender/Cargo.toml` 检出同一提交的
[MacinRender-ADM-Core](https://github.com/SakuzyPeng/MacinRender-ADM-Core) 供安装包取许可证原文，都放进被忽略的
`.ci-inputs/`。MacinRender 的 C ABI 由 Rust 实现，和 APAC 解码器
[MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core) 一样是普通的 Cargo 依赖，
随主程序一起编译和链接，不再需要 OpenBLAS 或 Boost。
然后在你的 shell 里指向规范表：

```bash
export MACINDECODE_AC4_SPEC_DIR="$PWD/.ci-inputs/ac4-core/spec"
```

```bat
set "MACINDECODE_AC4_SPEC_DIR=%CD%\.ci-inputs\ac4-core\spec"
```

`MACINDECODE_AC4_SPEC_DIR` 指向的目录里必须有 `generated/ts103190_pdf_tables.rs`、
`ts_103190_tables.c` 和 `ts_103190_tables_part2.c`。完整构建使用 CMake、C++20 编译器与 Rust 1.98。
下面的打包脚本会在同一个进程里准备输入再构建。

### 日常命令

```bash
cargo run
cargo test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

普通 `cargo test` 不需要音频设备，也不需要真实媒体。涉及硬件和真实媒体的回归测试是 ignored 的，
需要设置 `MACINDECODE_AC4_TEST_MEDIA` 后单独运行：

```sh
cargo test decoder::worker::tests::decodes_local_media_into_a_bounded_scene_buffer -- --ignored
cargo test decoder::worker::tests::seeks_real_media_across_epochs_on_the_open_file -- --ignored
cargo test backend::windows::tests::submits_decoded_scene_to_windows_spatial_audio -- --ignored
cargo test -p macindecode-windows-spatial-audio ended_renderer_releases_objects_without_entering_failed_state -- --ignored
```

真实媒体只放在仓库根目录被忽略的 `.local-test-media/`，不要提交到 Git。

### 打包

```sh
python scripts/package.py --target x86_64-pc-windows-msvc
python3 scripts/package.py --target aarch64-apple-darwin
```

脚本自己准备锁定的构建输入，构建 release，检查实际载荷、系统依赖、原生渲染和图形窗口，通过后才在
`dist/` 输出安装包、校验和与构建清单。PR、`main` 推送和手动触发都会在两个平台跑同一套流程，
详见 [安装包与 CI](docs/PACKAGING.md)。

## 文档

面向使用者的完整界面说明是[用户手册](docs/MANUAL.md)（[English](docs/MANUAL.en.md)）。

下面是设计文档（中文），讲的是代码怎么组织的：

[架构](docs/ARCHITECTURE.md) ·
[播放集成（MacinRender）](docs/MACINRENDER.md) ·
[Windows 解码](docs/WINDOWS_DECODE.md) ·
[Windows Spatial Audio](docs/WINDOWS_SPATIAL_AUDIO.md) ·
[播放列表与持久化](docs/PLAYLISTS.md) ·
[数据目录与 SOFA](docs/STORAGE.md) ·
[安装包与 CI](docs/PACKAGING.md)

## 解码与渲染组件

播放器本身不含解码或渲染算法，它们来自四个独立仓库，版本都锁定在 `Cargo.toml` 和
`crates/macinrender/Cargo.toml` 里：

| 组件 | 负责 |
| --- | --- |
| [MacinDecode-AC4-Core](https://github.com/SakuzyPeng/MacinDecode-AC4-Core) | AC-4 比特流检查与解码、MP4 容器 |
| [OpenJOC](https://github.com/chyinan/OpenJOC) | E-AC-3 / JOC 实验性第三方解码器（Apache-2.0），包含[本项目的对象 PCM 修改](vendor/openjoc-joc/UPSTREAM.md) |
| [MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core) | APAC 解码、CAF / MP4 容器与帧精确跳转 |
| [MacinRender-ADM-Core](https://github.com/SakuzyPeng/MacinRender-ADM-Core) | SAF VBAP、Triple Balance、SAF HRTF 双耳渲染与设备输出 |
| [PoseBridge](https://github.com/SakuzyPeng/PoseBridge) | BLE／USB 头追传感器 |

## 许可证

本项目采用 [MIT License](LICENSE)。应用的 About 页面内嵌了全部第三方依赖的许可声明。

内置演示曲目是帕赫贝尔的 D 大调卡农（*Canon per 3 Violini e Basso*，1694），作品已进入公有领域，
由本应用实时合成——**不包含任何录音**。乐谱转写自 Mutopia Project 发布的 LilyPond 制谱
（`Mutopia-2015/09/02-2047`，维护者 Michael Fischer v. Mollard），该制谱采用
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 许可。同一条署名也列在应用的 About 页面里。
