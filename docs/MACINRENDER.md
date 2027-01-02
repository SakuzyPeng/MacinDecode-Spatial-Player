# MacinRender 播放集成

Player 将 AC-4 Core、APAC Core 和 OpenJOC 产出的 Scene（对象或离散声道）转换为 renderer-native Scene，经 MacinRender C ABI v1.57
进行空间渲染及设备输出。Core 类型和平台指针均不进入 GUI；FFI 封装集中在独立 crate。

## 扬声器渲染后端

**设置 → 扬声器 / 系统 → 扬声器渲染器** 选择 SAF VBAP（默认）或 Triple Balance，**输出与模式** 页的渲染器一格是同一个选项。
macOS 的 SAF VBAP 沿用 Apple 几何，Triple Balance 使用标准几何。Windows 的两种算法和系统输出共用默认端点当前活动格式的几何预设。该选择只影响系统空间音频，软件双耳继续使用 SAF HRTF，Windows 对象直通保持原通路。旧设置缺少 `speaker_renderer` 时保持 VBAP；算法或几何改变会准备新输出并恢复当前播放位置。

当前固定 Core `4ac7b8c7` 提供 C ABI 1.57。播放器使用的接口最低要求为 1.57，编译和运行时均检查该版本。1.45 新增的 Triple Balance **D mode** 只用于 48 kHz 离线渲染，播放器的实时 Scene 流不使用。后台以 null 输出实际提交对象、LFE 和静音补齐床，检查 worker 完成后才启用对应布局，不以创建成功代替可播放。探测不打开音频设备，失败显示结构化 backend diagnostic。

Triple Balance 要求完整的 7.1.2 bed。播放器在原生边界为 LFE 增加九路永久静音的 bed 通道；普通对象照常提交，虚拟声道不占用播放器的源对象和表头。静音通道使用避开源 ID 的独立 ID，随 generation 重建，PCM 标为无信号，状态关闭且增益为零。源解码数据和场景元数据不修改。

Triple Balance 按固定的 `LFE1` 标签路由低频信号。若 A-JOC 为 LFE 提供了位置，播放器在提交前移除初始状态和后续更新中的位置，保留启用状态、增益及其渐变。实时播放和离线响度测量共用这项处理，无需开启 **元数据兼容**。

该床只承载一路 LFE。这些布局均自动合并双 LFE 输入。先应用各自的增益与静音，只有一路有信号时原电平通过，两路都有信号时将和乘以 `1/sqrt(2)`。合并结果只应用一次增益，22.2 使用第一个 LFE 输出。**LFE 路由** 只在 macOS 的扬声器页出现，用 SAF VBAP 输出 22.2 时才能调整（`OutputSettings::offers_lfe_routing`），其余情况变灰。Windows 只有一个 LFE 端点，不画这一行。LFE 床及 22.2 要求 48 kHz 输入；无 LFE 的 7.1.4 / 9.1.6 点源沿用 Core 的输入采样率范围。严格模式保留坐标和 headLocked 的对象级错误。启用 **元数据兼容** 时，仅在实时提交边界适配对象的初始状态和字段更新；坐标按布局夹取，头部锁定按场景固定提交，PCM、增益、原始场景和 LFE 路由均保持原义。

## 播放策略

- 自动模式：Windows 使用原始动态对象直通，macOS 使用系统空间音频。
- 系统空间音频下的离散节目按解码器报告的布局配置设备和扬声器标签，PCM 逐声道路由。APAC 22.2 始终配置 22.2 与独立 LFE1/LFE2。播放器不根据对象偏好缩小布局或复制低频。Windows 在设备末端使用一个 LFE 槽位。
- 系统空间音频下的对象节目默认 SAF VBAP，可选 Triple Balance。默认 7.1.4，也可选 9.1.6、22.2。Windows 默认端点的掩码包含 0x3FFFE 时可选 8.1.4.4，SAF VBAP 与 Triple Balance 均使用 17 路静态声道和单 LFE。
  macOS 上的 SAF VBAP 22.2 默认将单路 LFE 以每路 `1/sqrt(2)` 复制到双 LFE，也可选择 direct。
  SAF 的等功率模式由播放器按块生成两路目的 PCM，Core 使用 Direct，避免再次合成或复制。单路源补齐一个不与源 ID 冲突的输出 LFE ID，不进入源场景和电平表。
  检测在增益/静音之后按音频块执行（阈值 `1e-12`），不在逐采样过零点改变增益。Windows 对象直通只有一个 LFE 槽位：单路有信号时原电平通过，两路都有信号时按 `(LFE1 + LFE2) / sqrt(2)` 合成。
  更换 LFE 路由会准备新的输出并沿用当前播放位置，避免已排队 PCM 跨越两种归一化策略。
- 软件双耳使用 SAF HRTF，默认内置 SADIE II D1，可选择用户 SOFA。也可选择 [Room](#房间双耳)。
- 系统模式跟随系统默认输出。Windows 的固定床超出静态槽位的位置采用所选后端的几何；
  静态槽位的最终角度由 Windows 的空间化器决定。
- 朝向来源为 **自动** 时，Mac 优先使用 AirPods，缺失或权限不可用时使用手动朝向，Windows 直接使用手动朝向。
  也可以指定手动、固定、AirPods、[OSC](#osc-外部头追) 或 [PoseBridge](#posebridge-内置设备头追)。
  系统空间音频模式保持上游中性姿态，macOS 的系统头追由系统负责。

软件双耳的设备输出在主音量之后使用两耳联动的采样峰值保护：5 ms 前视、100 ms 释放，
上限为 -1 dBFS。自定义 SOFA 的增益和多对象叠加可能让浮点双耳输出超过满幅；保护器会在
miniaudio 硬限幅之前平滑降低两耳增益。未触发保护时按原音量逐采样通过，低音量不会被
预先限幅。前视缓存保留暂停位置，并在 seek/新 epoch 时清空；结尾完整排出，媒体帧数不变。
原生 Scene 的浮点拉取仍保留超满幅数据，系统空间音频交由系统处理最终输出。

## 设置页的分区

设置页由 `app::settings_window` 绘制：左侧是分区（`SettingsSection`），右侧是选中的那一页。四个渲染引擎（`ActiveEngine`）各占一页，
即 SAF HRTF、房间渲染器、扬声器 / 系统和对象直通，最后一页只在支持的平台出现。耳机补偿和头部追踪也各有一页。这些页都不随播放模式增减，
任何时候都可以进去查看和预先配置。

播放模式和渲染器在 **输出与模式** 里选。`ActiveEngine::of` 从设置推出正在使用的引擎，左栏的绿色标记和右侧顶栏的状态都由它决定。
**浏览不等于切换**：打开另一个引擎的页面时，顶栏给出 **切换到…**，点了才由 `ActiveEngine::apply_to` 改动模式和渲染器。

分区列表在内容之外，位置与任何一页的长度无关。自己就比屏幕高的一页（耳机补偿）因此顶不走别的分区。
没有打开的分区什么都不画，没有控件可以查，所以设置搜索用 `settings_window::search` 里手写的索引，新增设置项时要一并登记。

**耳机补偿** 一页按「选 → 调 → 看结果」分三段（`draw_hptf_chooser` / `draw_hptf_knobs` / `draw_hptf_response`），这也是三者相互依赖的
顺序：ghost 画哪一份由选择区报出的悬停行决定，曲线画什么由旋钮决定。写盘那一步是 `stage_tuned_profiles`，不碰任何应用状态，
因此那条 `#` 来源注释与文件名可以脱离 GUI 直接测。

## 房间双耳

软件双耳有两个渲染器，SAF HRTF（默认）和 Room，在 **输出与模式 → 渲染器** 里选，与系统空间音频的
扬声器渲染器同构——两者向同一个立体声设备写同样的两声道，所以是模式内的选择而不是新模式，
设备、头追和耳机补偿都沿用软件双耳。偏好字段为 `binaural_renderer`（`saf-hrtf` / `room`），
旧设置缺省为 SAF HRTF。首次选择 Room 使用内置 48 kHz 均衡参考聆听室 v1 和 SADIE II D1。Room 另存 `room`（自选房间清单，空为内置房间）、`room_hrir`（个人 HRIR 包清单，空为房间包
默认绑定）、`room_scale`（`automatic` / `fixed`，缺省自动）和 `room_metres_per_unit`（固定比例的值，
0.01–100，默认 1.5；加载时钳入范围，非有限值回到默认；自动时保留，改回固定即恢复），对应上游
C ABI 的 `adm_room_config_t`：自动即 `metres_per_unit = 0`（1.49 起，也是上游默认），以听者为原点，
各轴正负 1 分别映射到该方向墙面减去 `boundary_clearance`（见上游 `ROOM_COORDINATE_MAPPING.md`）。房间包和通过 `distance_index.json` 选择的多距离 HRIR 集合在后台复制到 `rooms/` 的独立子目录。渲染器从托管索引加载各距离层。

`room_hrir` 也可直接指向 SOFA 文件或已准备的 HRIR 清单。渲染器在创建会话时按测量距离将单个 SOFA 分层，各层须覆盖相同的方向网格。
多距离 SOFA 文件和按双精度计的完整 `Data.IR` 各限 1 GiB。单距离文件、单层数据和房间数组仍各限 256 MiB。

内置房间取自 ADM Core 的 `resources/rooms/candidates/reference-v1-audition/48000`（MIT）。
标称晚场预延迟为 30 ms，晚场发送比校正参考监听室低 9 dB。包内附带 7.1.4、9.1.6 和 22.2 的虚拟音箱校准，
包括 22.2 的两个独立低音箱滤波器。
在自动坐标映射下，APAC 22.2 的两个 LFE 按各自输入电平送入这两个滤波器。单低音总线仍按有信号的输入路数归一化。
SAF HRTF 和内置房间共用约克大学 SADIE II D1（Neumann KU100）48 kHz SOFA，含 8,802 个测量方向，每耳 256 个采样点。
程序嵌入无损压缩的官方 SOFA，首次使用时解压，后续会话复用同一路径。临时文件被清理后，下次使用时重新解压。
内置 SOFA、内置房间和调整电平后的房间清单优先使用进程的临时目录。如果该目录已被清理或不可写，渲染器会在 macOS 的 `/tmp` 或 Windows 的 `%LOCALAPPDATA%\Temp` 重试创建临时文件或目录。
自选房间保留自己的 HRIR 绑定，个人 SOFA 或 HRIR 可覆盖默认值。用户指定的资源缺失时仍会报错。

房间信息卡（`room_package.rs`）读取 `mradm.room` v1/v2 清单的明文几何字段（`dimensions`、`listener`、
`reference_distance`、`minimum_distance`、`boundary_clearance`），按路径缓存，重新选择同一房间包即重读；
清单上限 1 MiB，房间各边沿用 Core 的 1–50 m 范围，坐标为 x 前后、y 左右、z 上。判定只覆盖 BS.1116-3 / EBU Tech 3276 的几何
建议（面积、比例、整数比、左右对称），名义 Tm 只作为目标值显示。衰减和早反射属于上游
`check-acoustics.py` 对滤波器的测量，播放器不读取、不推算也不声明。到墙距离按上游的射线约束和
`boundary_clearance` 计算各仰角最坏方位的最大半径；单位距离电平差为
`20·log10(reference_distance / max(scale, minimum_distance))`，未计入被墙拉回后的进一步变化。自动比例下
卡片改为列出前、后、左、右、上、下六个方向的单位距离（`RoomGeometry::wall_reach`），电平差按其中最远与
最近给出范围。

卡片只负责认出是哪一份：显示 `room.json` 原始字节的 SHA-256，并与 `room_package::KNOWN_PRESETS`
比对，逐字节一致即标为上游发布的预设。清单记录每个组件的大小与 SHA-256，渲染器加载时逐一核对，所以清单
哈希即可代表整个房间包；上游让清单在各平台保持 LF，保证同一份字节。上游新增预设时把清单哈希加进该表；
未列出的包只是不被认出，不会被拒绝。内置参考房间的 `assets/rooms/reference-7x6x3.2-v1-audition-48000/room.json`
是上游清单的原样副本，`.gitattributes` 禁止对它做换行转换。

### 3D 场景的房间视图

`SceneInput::room` 有值时，`scene::build` 画房间视图而不是声像器方盒；`PlayerApp::room_view` 在
`OutputSettings::room_selected()`、房间包可读且视觉与舞台的 **绘制建模房间**（偏好字段
`room_view`，默认开）同时成立时给出它，每帧按当前比例（`OutputSettings::room_fixed_scale`，自动为 `None`）构造。对象的位置统一走
`scene::object_position`：方块、落地线、足迹、轨迹和 app 画的铭牌（`nameplate_anchor`）都问同一处，
互相不会对不上。普通视图的输出不变：用同一组对象和相机，经 wgpu 实际渲染的图像与改动前逐字节相同。

`scene3d/room.rs` 把清单里的房间按真实比例画进场景：房间较长的一边对齐普通场景的房间宽度，耳朵仍在
世界原点，房间 x 前、y 左、z 上转为场景的 −Z、−X、+Y；对象与人偶保持各自的世界尺寸。

- **只画实际位置。** `RoomView::place` 逐项转写上游 `mradm-dsp` 的 `room::geometry::position`：固定比例按
  Scene unit 缩放整个向量，自动比例按 `wall_reach` 逐轴缩放到该方向的墙；之后都至少保持 `minimum_distance`，
  沿自身射线停在第一面墙的 `boundary_clearance` 之内。
  屏幕参考对象也应用极坐标边缘变换。头部锁定对象先按会话创建时的房间在头部坐标系里完成放置，再随头部转到画面中。
  位于听者正中的声源按初始方向放在正前方。
- **LFE 只参与渲染。** 场景视图省略 LFE 标记。内置房间的 22.2 校准为左右低音箱分别应用位置与滤波器。
- **切开的墙。** 朝向相机的面（内法线与指向眼睛的方向点积不大于零）只画棱，其余面画全。
- **装修只读吸声系数。** 墙面按 0.6 m 间距排竖向模块，每块宽度为该面 8 个频带的平均吸声系数乘以间距；
  天花板同样排方形面板；地面不排，作为米制标尺。没有门、窗、扩散体或低频陷阱，因为模型里没有。
- **地面标尺从听者量起**，0.5 m 一格、1 m 一粗线，两条中轴穿过听者，裁到房间内。
- **Scene 单位立方体**以耳朵为中心、按 Scene unit 缩放，每条棱在可达体积（房间减去 `boundary_clearance`，
  听者在内且为凸体，所以内部的点都按要求的位置发声）处切分，可达与否分开标记；`minimum_distance` 不画。
  自动比例下立方体就是可达体积本身，顶点直接取在留距面上，不经加减，免得舍入切出碎棱。
- **听者坐着。** 用 Minecraft 的骑乘坐姿（`HumanoidModel`：腿前倾 1.4137 rad、外展 π/10，手臂前倾 π/5；
  腿的 0.0785 rad 绕自身长轴的滚转省略）。坐姿只把整条肢体绕关节旋转，不切分肢体，所以皮肤贴图不变；
  `figure::Pose` 是关节的唯一描述，人偶的方块和皮肤的每个像素都经过它。站姿在 `Pose::posed` 里直接返回原坐标，
  普通场景的输出逐位不变。头部中心固定在监听点；人按真实尺寸，1 格 = 0.05 m（1.6 m），并以耳高的 1/24 为上限，
  保证座面至少离地耳高的四分之一。
- **两种视图之间的过渡。** `scene3d/switch.rs` 把切换写成一个进度 `progress`（0 为方盒，1 为房间）
  的函数，`SceneInput::room` 是 `InRoom { view, progress }`。四段互相略有重叠、各自 smoothstep：
  `morph`（0–0.40，方盒到单位立方体包围盒、地面高度、人偶尺寸、对象位置、LFE 缩小，响度铭牌跟随箱体直到它消失）、
  `rise`（0.30–0.70，墙面、面板和房间棱从足迹所在的当前地面升起，方盒的可达棱逐渐拉开虚线间距，越界段转为警示色）、
  `seat`（0.55–0.85，椅子从听者脚下的地面长出）、`sit`（0.65–1.0，`Pose::Sitting` 把每个关节转过相应比例，
  `Stance::sitting` 在途中把身体托在地面以上）。每段在两端严格取 0 和 1，`mix` 在两端原样返回端点，
  所以停稳的两种视图与没有过渡时逐位相同（三种比例、两个机位、标号开关都比对过网格）。
  对象途中按直线从 `object_world_position` 走到 `RoomView::place`，头部锁定对象两端都随头部转动，
  所以过渡期间 app 不再先旋转镜像帧。`RoomSwitch` 按墙钟计时（`ROOM_SWITCH_SECONDS` = 1.6 s），
  离开时保留最后的房间并持续更新头部姿态；第一次出现和 `Notice::Boot` 之后直接落在当前状态，不播放；
  换房间包是直接切换。
- **座椅只为坐姿而设。** 低靠背、无扶手、四条腿：座面顶正好是大腿下沿与髋关节相接处，靠背前沿贴住躯干背面，
  顶端在肩关节以下，从默认相机（左肩后上方）看只挡住躯干。颜色比人偶浅、不用强调色。座椅不在房间模型里，
  没有声学作用。

屏幕映射存于 `room_screen`（`backend/screen.rs` 的 `ScreenSettings`）：重放屏幕与自定义制作屏幕
各自带开关，关闭时保留几何。`config_json` 生成 C ABI 1.47 引入的
`mradm.screen-config` v1，随会话创建传入，关闭的屏幕省略，即用上游缺省（无重放屏幕＝位置不变；无制作屏幕＝
标准 58°／1.78）。`ScreenGeometry::edges` 逐项转写上游 `mradm-dsp` 的 `room::screen::edges`，
供界面在提交前拒绝渲染器不接受的几何；最终判断仍在渲染器。存储中被拒的几何在加载时回到标准屏幕。
界面以草稿编辑、Apply 一次提交，因为屏幕随会话固定，每次提交都会准备新输出。
AC-4 Scene 的 `screen_factor` 按 Core 的 ADM 导出规则转换成 `screenRef`。房间流保留初始标记及其变化，
包括 seek 裁剪后的首帧。

切换渲染器、对象输入、虚拟扬声器的布局、HRIR、比例或屏幕需要新会话。播放中只换房间时，运行中的会话通过
`adm_scene_stream_switch_room` 后台准备并交叉淡化。

### 播放

`OutputSettings::renderer` 在选中 Room 时给 `native::RendererSettings` 带上
`native::RoomSettings`（清单、档位、HRIR、`metres_per_unit`（自动为 `None`）、屏幕 JSON（`maps()` 为假时为
`None`））。crate 据此选渲染器 8（`ADM_RENDERER_ROOM_BINAURAL`），`sofa` 留空，HRIR 经
`adm_room_config_t.hrir_manifest` 传入；会话经 `adm_create_scene_stream_with_room_quality` 创建，房间包用
`adm_room_load` 载入、调用返回即释放（上游的流与切换请求各自持有所需的包）。Light 档需要 C ABI 1.51。

- **房间质量** 支持轻量（默认，`light`）和完整（`realtime`）。
  轻量使用较短的滤波器、二阶早反射和单晚场以减少计算量。完整保留全部滤波器和多锚点晚场。
  切换档位会准备新的播放会话。
- **早反射与晚场电平**是可热切换的房间参数。晚场增益通过 C ABI 1.52 的 `late_level_db` 传入，完全静音时将播放用清单的 `late_energy` 置零。早反射按各频带剩余反射能量乘以 `10^(dB/10)`，每次反射最多保留全部入射能量。空间包的 `early_scatter` FIR 按振幅增益缩放，早场静音时写为零。后台从原始包准备临时清单，校验原资产并保留原 HRIR 绑定，两项 0 dB 时直接使用原始清单。
- Room 的处理时钟和 presented frames 跟随已加载房间包的 48/96 kHz 采样率，内置房间为 48 kHz。
  源与房间同采样率时直接提交。否则 `Session` 在渲染前按元素 ID 交织对象、固定音箱和 LFE，用 ADM Core 的多声道 sinc 重采样器统一转换，保留跨块滤波历史。按绝对采样位置向上取整换算帧边界、事件和渐变，补偿滤波延迟后按对应的元数据提交，队列满时只重试尚未提交的输出。配置代际变化与 EOS 先排尽尾部，跳转直接丢弃旧 epoch 的滤波状态。播放头和场景历史使用源时间轴；离线计量、耳机补偿和导出音轨使用渲染后的采样率。
  APAC 解码在验证容器布局后随 Scene generation 保留固定音箱身份。ROOM 把 7.1.4、9.1.6、22.2 的全频输入声明为带原生位置和对应标签的 DirectSpeakers，LFE 按语义次序传入。使用自动坐标与校准房间时，Core 将这些输入映射到实测音箱并应用延时、电平及 LFE FIR。动态内容继续走 Objects。
- **运行中换房。** 房间采样率改变时准备新输出，按当前呈现位置重新定位。同采样率时可以交叉淡化。读取房间包和校验组件在独立线程和独立 C ABI context 中进行。音频生产线程接收
  已验证的包，向当前播放 epoch 提交请求。播放器在 `applied_revision` 确认后保存新路径并更新房间视图，
  暂停时仍可显示准备失败。跳转或节目结束取消尚未生效的请求时，界面报告取消并保留已应用的设置。
  Core 在跳转时保留已经开始交叉淡化的房间，播放器也会接受该应用版本。换房沿用会话创建时的档位、HRIR、比例和屏幕。
- **会话复用。** `replace_source` 换曲时比较会话固定的 HRIR 绑定、档位、比例、屏幕和虚拟扬声器的布局。房间包和早晚场电平通过 `switch` 更新。
- **尾声。** 房间的混响在节目结束后继续播放，`presented` 会超过节目长度（合成房间约 4441 帧），播放头仍封顶在
  节目末尾。`probe_player_renderer` 对房间会话允许 `presented` 超过换算后的节目长度。
- **测试。** crate 的 `room_tests` 与 `backend::controller` 的房间用例用上游 checkout 里的合成房间
  `tests/fixtures/room/synthetic`（构建脚本经 `MACINRENDER_CORE_SOURCE` 交给测试），在定时 null 输出上
  覆盖创建、对象与 LFE、自动与固定比例、播放中与暂停时换房、缺失的包、44.1 kHz 输入、96 kHz 房间和重采样队列重试。

### 虚拟扬声器

`room_objects`（`direct` / `speakers`，缺省 `direct`）决定对象直接作为房间里的声源，还是先混到一组固定扬声器；`room_speakers`
是那组扬声器的布局（7.1.4、9.1.6、22.2，缺省 7.1.4），与系统输出的 `layout` 无关。两个字段取缺省值时不写入设置，
因为响度缓存以序列化后的设置为键，已有的测量结果要继续有效。`OutputSettings::virtual_speakers` 给出选中的布局，
`speakers_for(scene)` 再排除离散声道节目：它们自带扬声器，仍走原来的 DirectSpeakers 路径。

- **混音在绑定层。** `RoomSettings::speakers` 选布局，对象场景用 `Session::configure_on_speakers` 建立 generation，
  `speaker_array.rs` 的 `SpeakerMix` 用 Core 的 `mradm_render::live_triple_balance` 混音（与系统输出同一个声像器，不做尺寸扩散，也不加平滑）。
  布局的声道顺序取自 Core 的标准布局，与 APAC 固定布局的声道顺序和标签一致，有测试固定这一点。
- **房间收到完整的阵列。** 全频声道是带标签和标称位置的 DirectSpeakers，再加 LFE，恰好 12、16 或 24 路。Core 只在这种 generation
  里、并且使用自动比例时才套用房间包的逐箱校准，所以缺少的 LFE 也要占一路静音，`room_fixed_scale` 在这个模式下总是 `None`。
  站在扬声器位置上的对象，与离散声道节目里那一路的输出相差不超过 1e-6。
- **先混音，后重采样。** 混音用节目的采样率，之后才进入换算到房间采样率的转换器。Core 的 Triple Balance 只在 48 kHz 提供 22.2，
  所以 22.2 只能播放 48 kHz 的节目，与房间的采样率无关。`validate_source` 在准备新输出之前就拒绝不合适的组合，原来的输出继续播放。
- **背压。** 声像器每混一块就向前走一步，被拒绝的块不能再混一次。`Session::submit` 先确认流或转换器装得下这一块（流的输入队列为
  `INPUT_QUEUE` = 32768 帧），装不下就在混音之前返回 `false`。测试比较了队列始终很空和始终很满两种提交方式，输出逐位相同。
- **元数据。** `TripleBalanceMetadata` 在这里总是启用修正，不看系统输出的 **元数据兼容** 开关：坐标夹到声像器的范围内
  （7.1.4 和 9.1.6 的 z 不小于 0），渐变越界处补上拐点，去掉头部锁定。屏幕映射原本由房间完成，声像器没有屏幕，
  因此混音前按解码器的原始时间轴取出运动中的位置，再逐样本用 `ScreenMapping::scene_position` 映射到重放屏幕。
  静止段只提交变化点，切换屏幕参考保留原有的位置和增益渐变。映射后不再带屏幕标记。
- **LFE** 绕过对象混音。只有一路的布局把两路 LFE 等功率合成一路。22.2 保留两个输入槽位，房间有独立低音箱时将单路 LFE 等功率复制到两路。共用低频通道时单路只送一次，双路按离散 22.2 的规则归一化。
- **按声道电平** 经 `room_channels` 绑定到虚拟扬声器的声源编号。换曲时 `same_room_channels` 比较两首节目得到的
  `source_levels_json`，相同就沿用会话：对象节目和同布局的离散节目可以在一个会话里交替播放。
- **文件内切换布局** 时，导出和响度分析也逐段比较声源编号与电平的对应关系。映射变化时先拉取到按房间采样率换算的绝对边界，
  在该处重新绑定房间，保留耳机补偿的滤波状态。下一段从同一时刻开始，旧房间的混响尾声不占用下一段的时间。
  预览和导出画面逐块识别离散声道，后续的对象段沿用打开导出窗口时选择的显示方式。
- **画面。** `Session::mixed` 返回最近一块里每只扬声器播放的 PCM，在进入房间之前。`mixed_block` 把它变成一个离散声道的 Scene block：
  声道名来自 `FixedLayout`，LFE 沿用音源的编号和元数据，去掉曲目响度增益，低于 −160 dBFS 的样本归零
  （声像器的舍入残差约为 1e-16，不归零表头就永远停不下来）。它与对象共用 `MetadataFrame` 历史，在同一个呈现时刻写入第二面镜像
  （`Views::speakers`）。偏好 `speakers_on_stage`（默认开）决定舞台读哪一面，切换时表头重新计量。
  导出的画面可能没有音频会话，所以 `offline::Pictures::Speakers` 用 `StageMix` 单独混一遍。
- **看原始对象时** `RoomView::played_by_speakers` 让头部锁定的对象留在房间里，方盒视图和导出画面同样不再随头旋转它们。
- **计算量。** 用内置房间离线渲染 16 个对象的 Demo（Light 档），7.1.4 的耗时略低于直接渲染，9.1.6 相当，22.2 多两到三成。混音约占 7.1.4 总耗时的五分之一。

房间视图仍在播放器里按上游规则重算放置，因为画面要对齐设备的呈现位置：`Control::room_source` 包装的
`adm_scene_stream_room_source_json` 是渲染线程每渲染完一块后取的快照，时刻是那一块的末尾，比正在听到的
超前一个输出队列，而 JSON 里不带这个时刻，播放器无法把它对回呈现位置。所以它只用来核对：
`backend::macinrender::tests::the_room_view_places_every_source_where_the_room_renderer_does` 在合成房间里
放 7 个声源（正前、越过墙角、地板以下、头顶、左上、耳朵处、头部锁定），在自动、1.5 m、4.0 m 三种比例下
渲染到结束，要求 `RoomView::place` 与渲染器给出的位置相差不超过 1e-5 世界单位（比例偏 1% 即失败）。
`calibrated_room_view_places_each_speaker_at_its_rendered_position` 在内置房间里对三种布局的离散声道和虚拟扬声器做同样的核对。
上游若在快照里带上它对应的采样位置，就可以按呈现位置直接读取。

## 耳机补偿（HpTF）

载入 AutoEq 的 `ParametricEQ.txt`，由渲染器把它设计成双二阶级联，施加在交给耳机的两声道上。
**只有软件双耳可用**：多声道扬声器输出和系统空间音频把床交给操作系统做 HRTF，最终两声道不在本侧
生成，原生接口对这些输出返回 `ADM_ERROR_UNSUPPORTED`——是一个可显示的状态，不是失败。Windows
对象直通不经过 MacinRender，同样没有这一级。

补偿位于输出限幅器**上游**，被抬高的频段仍由 −1 dBFS 天花板保护。它刻意不进入 LUFS 表——换耳机
不应改变节目响度读数——但会改变 peak/RMS，因为那反映设备真正收到的信号。播放器自己的逐对象表头
读的是 Scene 帧，在渲染之前，本来就不受影响。

只支持 `ParametricEQ.txt`。AutoEq 的最小相位 `.wav` 需要约 2048 taps 才能把截断误差压到 0.1 dB，
要分块 FFT 卷积；十段双二阶约 60 flops/frame 且无依赖。两种格式**不是同一条曲线**（宽带约 1 dB、
20 kHz 约 3.2 dB），同时提供而不做电平匹配只会产生"哪种格式更好听"的伪结论。

### 响应曲线

设置里画出当前 profile 的级联响应，**把 preamp 和实际生效的额外衰减折进去**：顶线是满刻度，曲线到顶线的距离就是 preamp
买来的余量，图上的峰值就是渲染器报的 `max_response_db`，而不是一个形似的别的量。坐标轴固定
+3…−12 dB，只在曲线超出时才扩展——隔一会儿再载入另一份 profile，两条曲线仍要能用眼睛直接比，
自动缩放会悄悄毁掉这一点。

曲线由 `hptf_profile.rs` **独立解析** ParametricEQ 得到：同一份文档化格式的第二套实现，词表、默认 Q、
容错规则（跳过空行与 `#`、`OFF` 段不进级联、未知类型跳过、坏数值报错）都照渲染器的来。两套读法互相
对账，一共两道，都以渲染器为准——这正是 `backend::state` 用 `ebur128` 对账 K 加权的同一种做法。

**第一道在解析时**（v1.38 `adm_hptf_parse_parametric_eq`）。它不需要输出、不开文件，所以读到文件的那
一刻就能比，连 ghost 也能比。两边拿到的是**同一段文本**而不是同一个路径，"文件在中间改过"因此不成其
为解释。逐段比：类型、Fc、Gain、Q，外加 preamp 和启用段数，报第一处差异并指名到段——"两边不一致"没法
让人动手，"第 7 段的 Q"可以。四种结果都有话说：都读通而有出入、渲染器读不了这份、本侧读不了而渲染器
读得通（那说明错的是本侧），只有"两边读出同一件事"才什么都不说。

**第二道在运行时**：段数、preamp 和峰值这三项渲染器都会回报，运行中的曲线逐点叠加 `auto_trim_db`
后再对比峰值，开启自动衰减也继续校验。尚未运行时仅绘制文件响应，若勾选自动衰减，图上明确标明这是
衰减前的预览。解析对账命中时不再显示运行对账——前者指名到段，而后者这时只会把同一处毛病说成峰值挪
了位。

对账已经抓到过两处本侧的偏差，都已改掉：启用段数超过 32 时渲染器**拒收**而不是截断，`Preamp:` 必须
是有限数。

biquad 的响应与采样率有关，所以曲线按「路径 + 设计采样率」缓存，两者任一改变都重新读文件；没有
运行中的输出时按 Scene 输出固定的 48 kHz 绘制。当前这条和 ghost 各占一个槽位，扫过整个列表
也只在换到另一行时才读一次文件。文件列表的 **刷新** 连同槽位一起清掉，免得改过的文件还留着旧图。

悬停 `hptf/` 列表里的另一份，把它的曲线淡淡地画在当前这条后面，坐标轴同时覆盖两条——画到框外的对比
比没有还糟。它**只是画出来**：`set_hptf` 收不到任何东西，所以翻文件夹不会把正在试听的那一份交叉淡化
掉。峰值点只标当前这条，因为那个点是要拿去和渲染器对账的数，而 ghost 并没有在跑。指针停在已经选中
的那一行上不画 ghost——点一行之后指针仍停在它上面，选中的那一帧同时也是悬停的那一帧。没有选中任何
profile 时，ghost 就是整张图。

ghost 按文件原样画，不叠 `auto_trim_db`：那份衰减是渲染器为**正在跑的**那一条算出来的，套到另一份
上就是编造。当前这条确实带着衰减时两条线不是同一种量，图例给 ghost 标上“原样”说明这一点——
和未运行时标"衰减前"是同一条规矩。

### 两个旋钮

profile 之上给使用者两个控制，**只给两个**。这是个检视工具，摆十段 biquad 让人捏，会和它其余每一个
决定作对；两个有名有姓、可核对的旋钮不会。

**低频**（Bass）：105 Hz、Q 0.70 的低架，±6 dB。这两个数字就是 AutoEq `--bass-boost` 用的那一个架——所以
把一份 `wo_bass` 的 profile 加 +6，得到的是它发布的那份预设本身，而不是"差不多"。旋钮因此是可核对的。

**倾斜**（Tilt）：绕 1 kHz 的直线斜率，±2 dB/oct。

斜率这个控制值得说清楚，因为**显而易见的做法是错的**。一对共用转折点的高低架（"tilt EQ"的常见实现）
根本不是恒定斜率：Q 0.707 下它在 300 Hz 以下和 3 kHz 以上各自压平，实测对 −1 dB/oct 的直线最大差
**5.9 dB**，对 ±2 dB/oct 差 11.5 dB。在图上印一个 dB/oct 的数字，那不是含糊，是假的。

恒定的 dB/oct 是分数阶响应，不是双二阶。做法是把若干低架的转折点摆到**被倾斜的频段之外**，让 20 Hz–
20 kHz 落在阶梯连成的那段直线上。本侧用三段，Q 0.38，转折点按 1 Hz–20 kHz 等比分布（5.2 / 141 /
3839 Hz），每段增益 `-tilt · log2(20000/1) / 3`。实测：44.1 / 48 / 96 kHz 三个设计率下，±1 dB/oct 偏
直线不超过 **0.25 dB**，±2 dB/oct 不超过 0.50 dB。`the_tilt_is_a_straight_line_in_log_frequency`
钉的就是这件事，也正是面板敢印 dB/oct 的全部依据。

低架叠出来的阶梯整体抬升响应而不是绕轴翘板，所以还要把这份抬升从 preamp 里扣回去，否则"倾斜"就变成
了倾斜加音量。扣多少是**测出来的**：每 dB/oct 抬 4.38 dB，从 44.1 kHz 到 192 kHz 只动 0.02 dB，所以
一个常数够用。理想阶跃会是 `log2(20000/1000) = 4.32`——真实的架不是阶跃，差的就是这 0.06。低架不需要
这项补偿：把低频抬起来正是它的全部用意。

### 派生段附加，不并入

旋钮产生的段**附加在 profile 的级联后面**，一路到渲染器都不并进去。两边都不出手时走原路：
`adm_scene_output_set_hptf_ex` 读文件，也就是 v1.39 那条不占输出控制锁的路——把旋钮转回零，恢复的
是和没有旋钮的版本完全相同的路径。任一旋钮离开零点，则由 `hptf-preparation` 线程读文件、本侧解析、
附加派生段，走 v1.38 的 `adm_scene_output_set_hptf_parameters` 下发内存中的级联，不再经文件。

profile 的段数加派生段超过 32 时**拒绝**而不是丢弃尾巴，理由和解析时一样：渲染器会拒收，画一条它不会
播的曲线比报错更糟。

面板上派生段单独计数（例如“10 个频段 + 4 个调整”），旋钮不在零点时用虚线另画一条"profile 本身"。文件
要的和使用者要的，任何时候都分得开——这正是这块面板拿掉"compensation"一词的那条道理。

### 左右耳分开

C ABI 1.50 的 `adm_scene_output_set_hptf_stereo_ex`（左右各一个文件）、
`adm_scene_output_set_hptf_stereo_parameters`（左右各一组内存级联）和
`adm_scene_output_get_hptf_stereo_info` 已绑定，三个新 POD 的 size 与关键 offset 进了 `abi_probe.c` 的对拍。
上游约定：左右作为**同一个 revision** 发布，失败时整对保留原配置；空路径或零段加 0 dB preamp 表示该耳没有 PEQ，
但仍承受**两耳共同**的 `AUTO_TRIM` 衰减；两耳配置不同时旧的单耳 `get_hptf_info` 返回 UNSUPPORTED。
所以播放器读状态**一律**走双耳查询，`HptfStatus` 按耳给出 `left` / `right`，`applied_revision` 只有一个。

设置文件从 v2 起在 `output.headphones` 下用 `shared` 和 `pair` 分别保存文件路径及低频、倾斜、自动衰减。分耳配置的两个文件齐备后作为一次修订下发，两耳使用相同的调整和自动衰减量。
`bypassed` 作用于两耳。旁路及未配齐时，输出使用空级联、零调整和关闭的自动衰减。快速切换会在准备线程完成当前请求后应用最新选择。
`separate_ears` 决定编辑和播放哪一套。旧设置的 `hptf` 和 `hptf_right` 按保存时的模式迁移；分耳设置缺少独立的共享文件时，共享方案留空。

准备失败时，控制器恢复上次被接受的完整 HpTF 设置，包括旁路状态和两个方案，避免把一侧的文件写入另一套配置。新输出尚无已接受的配置时保持旁路，文件选择保留供修正。
`active_hptf` 对照运行中的修订号返回正在生效的左右路径。共享模式下两者相同。

**另存为…** 在分耳时每耳各写一份（来源相同则只写一份、两耳共用），文件导入改为
`Catalog::refresh(Vec<PathBuf>)` 按序导入多份，`hptf_targets` 记下每份对应哪只耳朵；选中与旋钮归零仍是同一次 settings 变更。
每份文件单独暂存，导入器负责处理目标目录重名。批次失败时会回滚本次创建的文件。

### 存成 profile

**另存为…** 把 profile 加调整写成一份普通的 ParametricEQ 文件，经**现有的导入路径**进 `hptf/`，
选中它，旋钮归零。调好的设置于是变成一份正常的、有哈希有索引、可以拷给别人的 profile，而不是
`settings.json` 里两个别人看不见的数。

数字按「读回来仍是同一个 double」的长度打印——通常两位小数，偶尔十七位。派生段的转折点（5.196…Hz）
不是谁打出来的数，为了好看四舍五入就是存了另一份东西。`a_saved_profile_reads_back_as_the_very_same_cascade`
比的是 `to_bits()` 而不是容差：存下来的必须**就是**刚才在听的那一份。

来源写在 `#` 注释里（两边解析器都跳过），文件名同时带上来源和做了什么——
`Sony_MDR-MV1 (bass +2.5 dB, tilt -1.00 dB per octave).txt`。合并之后，这两处是仅剩的记录。内容完全
相同的两次保存由导入路径按哈希去重，不会多出一份。

选中新文件和旋钮归零是**同一次** settings 变更。分开做会有一帧用着已经烘进调整的新 profile、旋钮却
还在原位，等于把调整叠了两次。暂存目录一直活到导入读完为止，它的存在本身也是「这次导入是一次保存」
的标记。
导入失败或工作线程未能启动时也会清理暂存目录和保存标记，保留原 profile 与旋钮值，避免下一次普通导入
被误判为保存完成而归零旋钮。

### 目标由文件决定，播放器不作断言

profile 里只有一行 `Preamp:` 和若干 biquad，**不携带目标曲线或测量来源**。同一副耳机、同一支人工头，
换一条目标就是完全不同的一份文件，而播放器无从分辨。因此设置里只显示文件名，以及实际生效的段数、
preamp 和 `max_response_db`——都是能从运行中的级联读回来的事实——不出现"补偿到某某目标"这类它验证不了的说法。

选哪条目标是使用者的事，但要和 SOFA 的参考场配套才有意义。补偿是 `target − raw`：只要目标和测量出自
同一支人工头，耦合器自身的响应在相减时抵消，所以不同装置算出的补偿彼此可比；**但不能把一支装置的目标
套到另一支装置的测量上**，那会把两者的响应差整个灌进曲线。

SADIE D1 KU100 这类做过扩散场均衡的 HRTF，应配扩散场目标的 profile：方向无关成分两边对消，留下的才是
携带定位的方向相关部分。AutoEq 仓库发布的预设目标是 Harman over-ear 2018，并且显式加了 6 dB 低音搁架
（其命令行是 `--target=..._wo_bass --bass-boost=6`），用在这条链路上等于额外叠一道低音抬升和高频下倾——
听感上更讨好，但不是 HRTF 假定的参考。

解析与系数设计在调用线程同步完成，坏文件直接报错，不打扰音频线程；播放器为此使用独立的
`hptf-preparation` 线程，通过 v1.39 的 `adm_scene_output_set_hptf_ex` 准备补偿。

v1.38 的内存参数接口也已绑定：`adm_hptf_band_t` / `adm_hptf_parameters_t` 两个 POD（连同 size 与
offset 一起进了 `abi_probe.c` 的布局对拍），`parse_parametric_eq` 走一次性 context 把 AutoEq 文本解析到
调用方的数组里（先问段数再取值的两次调用），`Control::set_hptf_parameters` 直接下发内存中的级联、不经
文件。解析用于上面那道对账，下发用于旋钮离开零点时的派生级联：单份配置走它，左右分开走双耳版本
`Control::set_hptf_stereo_parameters`（`backend::HptfRequest::apply`）。
此接口独占每次调用的错误字符串，准备时不持有 Rust 共享 gate 或原生输出控制锁，慢读取与系数设计
不阻塞 Scene 提交、状态、暂停或音量；仅最终发布使用原生短锁。播放器串行化准备请求并携带 revision，
仅成功请求更新等待回调确认的 revision，失败不会覆盖最后成功的配置。换档位在 2048 帧窗口内线性混合两条级联，
即时生效不等 ring 排空；一次只有一个切换在途，最坏应用延迟为两个窗口。seek 的滤波器状态由原生
`begin_epoch` 连同峰值保护一起重置，播放器无需参与。

`Preamp:` 策略有两档。默认严格使用文件里的数值；`auto_trim` 按 20 Hz–20 kHz 幅度响应的保守上界
再压一点——这是频响界，不是瞬态限幅。设置里显示的 `max_response_db` 高于 0 表示该曲线可能触到天花板。

生效状态从输出实时派生，与 SOFA 同一套语义：选中不等于生效，`applied_revision` 回显到播放器
送出的 revision 才显示 **使用中**，在那之前是 **已选用**。渲染器能让补偿跨自己的后端和设备切换存活，但播放器重建输出
（换模式、换设备）会得到一个全新的输出对象，其上没有补偿，因此每次装载设置和每次建好输出都
重新对账一次。准备期间保存请求和最后成功配置各自的身份；失败时恢复最后成功配置及 preamp 策略，
保留实际生效状态，并允许修正文件后再次选择同一路径。

## 内容指定的逐对象头追

Player 消费 Core 的有效 `headphone_policy()`，只使用其中的跟踪参照系。`SceneRelative`
参与 world-to-head 逆旋转，`HeadRelative` 通过 renderer 的 `head_locked` 跳过补偿。
`Unspecified` 正常使用场景固定默认值；`Unsupported` 保留原因并按场景固定降级，诊断按当前
呈现时间显示。两者不启动新的头姿来源，也不自动切换输出。Bypass/Near/Mid/Far 继续不参与
播放器的声学处理；这些模式本身不会导致静音。

Player 调用 `semantic_complete(SemanticScope::Spatial)` 保留非耳机语义检查；缺少初始状态的
预热仍然不可播放。Core 的 `All` 检查和完整语义诊断保持严格含义，不被播放器降级改写。

`decoder::metadata` 在进入 FIFO 之前续接跨帧的位置与增益渐变；每个 block 携带当前起点和
各字段剩余目标。原生引擎保留有效 changed-fields，双耳各字段与 VBAP 的电平/声像分别计时。
头追字段在事件偏移处离散切换，不重启连续渐变。裁剪从这份统一时间线恢复剩余目标。

元素编号以黑色表示场景固定、白色表示头部固定，方块及轨迹沿用既有配色。未指定或降级为场景固定的对象使用黑色编号。
场景上方的两项统计来自与图形相同的呈现时间快照，统计全部对象（含超出显示上限的对象，不含 LFE）；
场景固定数量包含未指定及降级对象，尚无当前播放快照时显示破折号，暂停时保留当前数量。
场景镜像保留对象参照系及其轨迹，绘制时将跟头对象正向旋转到世界坐标；参照系改变清空该对象
轨迹，只有瞬时位置事件绘制跳变。Windows 对象直通按输出 quantum 应用相同跟踪策略。
系统空间音频的固定床不能保留逐对象跟头语义；出现相关内容时提供能力提示及软件双耳切换按钮，
用户选择的输出保持不变。没有专门的“3DOF 文件”识别或额外开关。

### 朝向控制面与全局按键

朝向是否归播放器持有，只由 `SpatialBackendKind::carries_head_orientation()` 回答（对 `resolved()`
之后的模式提问，`Automatic` 不是答案）：头追线程的 enable、**头部追踪** 页是否给控件、页内 PoseBridge 工具
的 enable，以及场景工具栏的朝向指示器是否绘制，四处同问一处。其余模式下头追线程把 goal 归零并直接落位，
呈现的是恒等姿态；指示器因此不画，否则就是拿一个笃定的零覆盖本程序并不知道的朝向。

朝向指示器（`app::head_puck`）取从后上方看听者的单一参照系：方框内的小方块沿圆周走到 `(-sin yaw, -cos yaw)` 方向，正前为上；中间的视线
是内侧圆的一条弦，法向偏移随 pitch 取负（抬头上移），方向随 roll 顺时针（从后看右耳下沉）。人工地平仪
会把这条线画在头自身的参照系里、与运动反向，但 yaw 在随头旋转的参照系里没有意义，所以两半统一取世界
参照系，线跟着头走而不是与之相反。颜色取 `HeadStatus::confidence()` 三档：Tracking 绿、Held 灰、
Degraded 红。Tracking 期间 `sync_output` 额外请求 33 ms 重绘——传感器在不播放时照样转，否则听者小人
和朝向指示器都落在 2 秒心跳上。

全局按键（默认 `R` 回正、`H` 暂停跟随、方向键转头，`Shift` 为细步长）从 `shortcuts::Shortcuts` 里查，用户可以改。
它们在面板之前读取。窗口失焦、菜单或模态对话框打开时，主窗口让出按键。听者按键还要求 `egui_wants_keyboard_input()` 为假，即无任何控件持有键盘焦点。应答过的按下从输入里取走，
使同一帧后绘的控件收不到。修饰键必须完全一致，只有转头的键多一个 `Shift` 时算细步长。按住不放时转头连续进行，回正和暂停只算一次。
同一帧中的按键按输入顺序生效，只合并相邻的转头步进。手动回中和转头共用姿态修订号，头追线程在下一次采样时采用最后请求的角度。
转头的按键与拖动都走 `manual_head`，可切换到 Manual 并从 AirPods 接管朝向。选中 PoseBridge 或 OSC
时禁用手动转动，回正只重建传感器参考。roll 不在任何按键或拖动轴上。

暂停键（默认 `H`）只在头追线程的 `Desired::held_pose` 中保存当前呈现姿态，不改 `HeadSource` 或持久设置。
暂停期间 AirPods、PoseBridge 和 OSC 继续采样并保持参考，线程向场景及音频输出发布同一个冻结姿态，状态为
`HeadStatus::Held`。再次按下后恢复当前采样；手动调整、回正、改变来源或停用播放器头控会清除暂停。
固定朝向来源下它不改变任何状态。

几何与角度算术在 `src/app/head_puck.rs`，不受输出门控，测试随 `cargo test` 在所有平台运行。

### 听者视角的朝向

舞台的听者视角（`src/app/listener_view.rs`）根据朝向来源处理拖动。

- **手动、固定或未接入传感器的 Automatic**。拖动走 `Command::Turn`，与朝向指示器共用手动控制。
  镜头松手后和下一次方向键操作都从最后请求的角度继续。这样头追线程约 24 ms 的平滑过程不会把画面拉回旧位置。
- **AirPods、PoseBridge、OSC 或已开始追踪的 Automatic**。每帧取一次头追线程发布的姿态，平滑后用它放置头部锁定对象并驱动镜头。
  拖动只给镜头加偏航和俯仰偏移，翻滚仍取传感器的读数。传感器继续采样，音频参考方向不变。
  `H` 暂停和恢复时保留偏移。双击场景空白处或再点 POV 可以清除偏移，`R` 和回中按钮还会重建传感器参考。
  离开 POV 或切换来源时清除偏移。持续更新的头姿和临时偏移不写入偏好，避免其他设置一直等不到 500 ms 的保存间隔。
- **系统空间音频或纯预览**。拖动只改变镜头朝向，松手后保留角度，双击或再点 POV 回正。

POV 追踪期间每次绘制都请求下一帧。`DeliveryCadence` 只在 PoseBridge 或 OSC 收到新数据时估算交付间隔，
AirPods 采用运动接口的轮询间隔。画面在最近一个间隔内按各帧的实际时长对四元数做球面插值和加权平均，
窗口限制在 16–64 ms。匀速转动的额外视觉延迟约为半个窗口。暂停跟随、数据过期、回中或离开视角时清空历史。
鼠标偏移在平滑后叠加。音频输出、头追诊断和离线导出均不经过这一步。

离线会话没有头追线程，朝向由 `OfflineSession::face` 设置。渲染器在取下一个输入块时才取走新朝向，
所以要先确认已经送入原生队列的样本全部渲染完（`adm_scene_stream_get_status` 的 `queued_input_samples` 为零），再设置朝向并提交下一块。
Room 需要重采样时，sinc 滤波器还会暂存前一块。朝向变化随对应的 `Span` 一起排队，在转换后的 PCM 即将进入原生队列时
才执行上述检查。重试和排空尾部时也沿用该块自己的朝向。
转头的位置因此与渲染快慢无关。朝向不变时不等待，静止视角和外部视角不付这个代价。设置朝向后的一段时间内渲染器改用较短的内部分块，
同一次导出重跑时末位舍入可能不同，差值在 −150 dB 以下。

## macOS 控制中心 Atmos 标识辅助

`atmos_label_assist` 默认开启并随音频设置持久化。**控制中心的「杜比全景声」标签仅在
macOS 系统空间音频的 7.1.4 输出时生效**，9.1.6 和 22.2 不生效。

辅助链仅在 7.1.4 系统空间音频输出时可启用。9.1.6、22.2 和软件双耳不启动辅助链，
设置中的开关不可用；切回 7.1.4 系统空间音频输出会恢复用户保存的选择。
开关热切换不重建 AC-4 解码器或主音频输出。

播放器在确认主音频呈现位置推进后，在同一进程启动公开 AVFoundation API 构建的静音
AVQueuePlayer。每个播放项独立安装 post-effects MTAudioProcessingTap，正常及错误路径
均清零输出；辅助链不消费 Scene FIFO，也不向 ASBR 传递音频。两个播放项循环使用内置
自制 JOC 文件，来源与摘要见 `assets/audio/`。每个播放项的连续时间线为 24 小时 46.08 秒：
MP4 sample table 将同一组 30.016 秒压缩包引用 2880 次，`mdat` 仅保留一份，文件约 1.45 MB。
原来的短文件每约 30 秒更换播放项和 tap；AirPods 实听报告开启辅助时偶发断音、关闭后正常。
长时间线移除了这些频繁交接，包引用交界不更换 AVPlayerItem、解码器或 tap。24 小时后的
播放项交接仍保留原有队列补充逻辑。2026-09-09，用户在当前 AirPods 的 7.1.4 系统空间音频
回放中重新开启标签辅助，确认不再出现此前的断音。编码器不是构建或运行依赖。

辅助状态由 SpatialOutputController 管理；准备备用输出不会启动辅助播放。暂停会释放辅助
播放项，因为单独 AVQueuePlayer.pause() 的实测仍会触发 tap 取样；恢复时重新建立辅助链。
seek、换曲、输出重建、结束及禁用会取消旧 generation，延迟完成的加载不能重新启动旧链。
默认输出设备改变后等待主 PCM 再次推进，再重建辅助链。辅助错误只显示在诊断中，不改变
主回放的成功/失败状态；本轮不自动重试，下一会话、设备变化或用户重新启用时再尝试。

原生代码静态链接在播放器自身的桥接 crate 中，不改变上游 MacinRender 公共 C ABI。
原生控制在主队列执行；Rust 析构只排入异步清理，不等待主队列。诊断的 Active 指辅助链
运行状态，并非对控制中心显示文字的自动检测。

`python3 scripts/test_atmos_asset.py` 验证素材可重现、压缩包逐字节不变，并在安装 FFmpeg 时
独立校验重复引用交界和 24 小时尾部的时间戳及包哈希。
`bash scripts/test-atmos-assist.sh 610` 验证真实原生加载、故障注入、异步取消、暂停恢复、
跨过 20 次原短素材交界而不更换播放项，以及 30 次重启后的资源回收。另用仅限测试的
一秒播放项验证最终队列交接。实际系统标识、听感和设备切换需在正式 `.app` 和对应耳机上另外验证。

## 时间线与线程

Scene FIFO 始终只有一个消费者。软件渲染路径由独立 producer 线程提交 PCM，保留有界的纯元数据
历史；图像位置按设备呈现进度解析。ASBR 的 PTS 时钟与渲染器已经 pull 的帧数独立，队列里的
未播放音频不推进 GUI。实时 callback 路径使用上一周期消费进度，精度明确为 callback 级。

Core 的元数据 bitmask 逐字段转换（例如 Core POSITION=bit 3，而 renderer POSITION=bit 2）。
重叠裁剪保留进行中的 ramp；缺口提交显式静音 Scene；seek 的 epoch 屏障同时清理设备及渲染队列。
软件路径允许 generation 在帧边界改变拓扑；同 generation 内改变元素集合会报错。

重播与跳回播放时间零点时，通过保留的文件句柄读取首个编码 AU 开始解码，保留 MP4 priming 所需的预卷。
不能直接跳到呈现时间为零的较晚同步样本，否则可能缺失 A-SPX 的跨帧历史。解码失败后，播放按钮
允许显式从头重试；重试复用打开的文件与索引、创建新的 Core 会话，并用新 epoch 丢弃旧事件与 Scene。
中途定位时，先在解码线程内验证与正常起播相同的预缓冲量，再发布 PCM、元数据与就绪事件；若随机访问点
缺少延迟控制所需的历史，可在发布之前退回更早的起点重试。剩余媒体不足预缓冲量时，在确认 EOS 后发布尾部。
解码失败会取消未完成的输出准备与交接、保留切换前的设置并重新启用设置控件，不会一直等待已销毁输出的就绪通知。

seek、单曲重播及切歌在输入采样率、输出设备、模式和布局兼容时复用同一原生会话与 HRTF。
切歌的 Opening 阶段只暂停旧输出并停止旧 reader；新 Scene 就绪后由同一 producer 递增原生 epoch，
清空设备、卷积／HpTF 历史、元数据及响度历史，再配置新对象集合。对象 ID、数量与 LFE 可以变化。
待处理的源替换仅保留最新请求；请求与快照发布共用序列屏障，旧轮次的 EOS 和位置不会覆盖新目标。
重置失败时允许一次完整重建；输出格式或设备不兼容、解码关闭等情况仍释放原会话。

SOFA 热切换在独立加载线程进行，使用拥有独立错误结果的 C ABI，避免阻塞送音或播放进度。
需要更换输出格式时，先在后台准备暂停状态的新输出，旧输出继续播放；准备成功后才从当时的呈现位置
进行安全 seek 和交接。准备失败或原播放 epoch 已改变时丢弃候选输出。SOFA 文件选择使用异步对话框。
实时双耳渲染器复用有界的只读 HRTF 缓存（最多四组、64 MiB），SOFA 路径、文件时间和大小变化会使缓存失效；
FFT 工作区、卷积尾部及对象状态仍由每个渲染器独立持有。
方向插值表另设共享只读缓存（最多八组、16 MiB），以有序方向坐标的浮点位模式识别几何，
不缓存音频历史。同一几何的并发准备只构建一次；HRIR 或采样率改变仍重新读取、转换频域数据。
因此完整频域数据超过 64 MiB 的大 SOFA 也能复用约 1.5 MiB 的插值表。
冷构建使用边邻接的三维 hull 和固定查询网格的包围盒树，直接生成稀疏权重，保留全部方向、
1° 网格、原有三角形优先顺序和归一化规则；没有降低 HRTF 精度或依赖磁盘预热。

实时双耳的对象运动与头追共用连续 HRTF 查表及输入历史卷积：相邻角度间连续插值，
新旧滤波器处理同一份完整输入历史，并保留插值后滤波器的全部响应。头姿等突变目标使用
持续 10 ms 的交叉渐变，连续对象元数据仍按各自的采样时间渐变。增益和 diffuse 在输入端
逐采样处理；静音尾部和跨帧历史不会在转头或对象运动时重新拼接。HRTF 幅度在初始化时缓存，
同样计入只读缓存的 64 MiB 上限。
实时路径在 FFT 与插值表准备完成后释放原始时域 HRIR 和测量方向数组，缓存只保留回放需要的
频域 HRTF、预计算幅度与压缩插值表；离线 SAF spreader 仍保留其需要的时域数据。以 48 kHz、777 方向、
双耳各 1024 taps 的数据集计算，每份实时缓存可释放约 6.1 MiB 原始数据，释放操作不改变已准备好的滤波器或采样精度。
头追改变预渲染上限时，生产端与消费端使用同一个有效起播门槛；已有缓冲达到新上限也会立即发布就绪，
避免循环重启时停在零帧并等待头追更新超时。输出缓冲超过一秒时，舞台会显示缓冲消息。
原生采集在自己的 NSOperationQueue 接收传感器回调，Rust 只轮询快照；停止时先排空回调。

独立头部控制线程使用 canonical X-right/Y-front/Z-up 四元数，yaw 绕 Z、pitch 绕 X、roll 绕 Y，
构成为 `Rz(yaw) Rx(pitch) Ry(roll)`。音频使用 world-to-head 逆旋转；场景保留世界坐标，角色
头部使用正向旋转。相机的 orbit/pan 不修改听者。窗口隐藏时传感器处理继续运行。

## 原生源码构建

默认 feature 包含 `decode` 和 `macinrender`。ADM Core 自 6.6 起以 Cargo 为构建入口：C ABI 由 Rust crate
`mradm-capi` 实现，C/C++ 岛与 libFLAC／libopus 由它依赖的 `mradm-islands-sys` 在构建脚本里经 `cmake`
crate 构建（始终 Release，开启 SOFA，不带 IAMF）。`crates/macinrender` 把 `mradm-capi` 作为普通 Cargo
依赖链入其 rlib，与播放器共用一个 Rust 依赖图和标准库，ThinLTO 下不会出现两份 std；播放器自己不再有
CMake 工程。`.cargo/config.toml` 的 `[env]` 让岛使用自带源码的编解码库
（`MR_ADM_FLAC_PROVIDER`／`MR_ADM_OPUS_PROVIDER=VENDORED`、`MR_ADM_CORE_USE_INSTALLED_DEPS=OFF`），
不取 Homebrew、vcpkg 或系统包；同名环境变量优先。

`crates/macinrender/build.rs` 只编译播放器自己的 C／Objective-C：

- `abi_probe.c`：按上游 `c_api.h` 报告结构体大小与字段偏移，`rust_layouts_match_the_actual_c_header`
  与 `raw.rs` 逐项比对；
- macOS 上的 `gui/native/mr_headmotion.m`（AirPods 运动）和 Atmos 标签辅助。

上游源码目录取自 `mradm-islands-sys` 交给依赖方的链接清单（`DEP_MRADM_ISLANDS_MANIFEST`）旁边的
`CMakeCache.txt`，即 Cargo 检出的同一份代码。构建脚本先审计清单：岛与编解码库必须是静态归档，
Windows 归档里的导入对象只允许 Rust std 自带的两个系统 DLL；系统库与框架按名链接。Windows 上清单记录的
MSVC 运行库（`msvc-runtime:`）必须是 `MultiThreaded`：上游按目标的 `crt-static` 选择岛与编解码库的 CRT，
播放器的 `.cargo/config.toml` 打开了它，安装包因此不带 Visual C++ 运行库。

### 跨平台逐位一致的前提

Core 的一致性 CI 把锁定提交的 PCM 用例（离线矩阵，Scene 双耳 / VBAP / Triple Balance / 设备 DSP，
44.1–96 kHz 重采样）设为 macOS arm64、Linux x64、Windows x64 逐位相同的门禁，依据是 ADR 0015–0018。
每种分块方式分别比较，跨分块的位相等不是契约。外部 SOFA、Apple 系统渲染器和真实设备另行验证。
房间 Realtime 和 Light 的处理契约见 ADR 0020。
播放器把 Core 的 Rust 链进自己的依赖图，因此要自己守住这些前提，`scripts/test_render_determinism.py`
对两个打包目标逐项检查：

- 根 `Cargo.toml` 的 `[patch.crates-io]` 重复 Core 自己的全部补丁：`sofar`、`rubato`、`rustfft`、
  `realfft`、`ebur128`、`rayon-core`。Cargo 只采用根 workspace 的补丁，少一项 Core 的代码就会链到
  crates.io 原版；准备好 `MACINRENDER_SOURCE_DIR` 时，测试还与上游 `rust/Cargo.toml` 的补丁列表比对；
- 这六个 crate 都取自 Core 的同一提交；
- `rustfft` 的特性恰为 `avx`、`mradm-scalar-default`、`neon`、`sse`：SIMD 内核照常编译，但
  `mradm-scalar-default` 让默认规划器保持标量，房间 Realtime 和 Light 显式请求原生规划器；`realfft` 与
  `rubato` 不启用任何特性；
- `nalgebra` 启用 `libm-force`，OM spreader 的 SVD 不走平台 C 库；
- `.cargo/config.toml` 不设 `target-cpu` 或 `+fma` / `+avx`。

ThinLTO 和 `codegen-units = 1` 不改变 Rust 的浮点语义，不在此列。这些检查不等于让播放器的安装包跑一遍
一致性矩阵；它们只保证链进来的是 Core 验收过的那份代码路径。

**升级 Core 改同一个提交的两处**：`crates/macinrender/Cargo.toml` 的 `mradm-*` 各项（`mradm-capi`、`mradm-dsp`、`mradm-scene`、`mradm-render`、`mradm-islands-sys`），
以及根 `Cargo.toml` `[patch.crates-io]` 的六项。`scripts/prepare_inputs.py` 从 `mradm-capi` 读出该提交，
检出到 `.ci-inputs/macinrender` 供安装包取许可证原文；打包时要求它与 Cargo 实际链接的检出是同一提交。

岛的 CMake 产物位于各 Cargo profile 的构建目录，测试、Clippy 与 Release 各编译一次。
`MRADM_NATIVE_CMAKE_ARGS` 可再传入以 `;` 分隔的 CMake 缓存项（设置它会替换 `[env]` 中的默认值，需自行保留
`MR_ADM_CORE_USE_INSTALLED_DEPS=OFF`）。没有 `macinrender` 时不需要 CMake 或 C++ 工具链：
`cargo run --no-default-features --features decode` 保留 Windows 对象直通以及 macOS/Linux 场景预览。
`--no-default-features` 为纯检查构建。

```bash
cargo build --release
python3 scripts/package-player.py
```

播放器静态链接 MacinRender C ABI 与头追桥接源码；传递依赖由岛的链接清单提供。
Mac `.app` 包含运动权限声明及本地签名，Windows 载荷是一个 EXE 加 `video-export/` 里的导出动态库，许可内嵌于关于页。
安装包检查实际载荷、系统依赖、原生渲染及图形窗口，详见 [安装包与 CI](PACKAGING.md)。
macOS 包使用圆角像素图标，Windows 可执行文件嵌入直角方块图标；窗口图标直接编译进程序。
图标源文件和再生成方式见 [应用图标](../assets/icons/README.md)。Windows 构建还需要 SDK 的资源编译器，
MSVC 构建会自动查找 `rc.exe`。
裸 `cargo run` 缺少应用权限声明时，AirPods 采集明确显示不可用并使用手动朝向。软件双耳模式
首次检测到支持设备时可能出现系统运动权限提示。实际三轴方向还应通过 AirPods 真机听验确认。


## OSC 外部头追

`HeadSource::Osc` 与内置设备库相互独立。只在输出允许播放器控制朝向且用户选择 OSC 时绑定 UDP，
默认监听 `127.0.0.1:8000`。允许网络接收时改为 `0.0.0.0`，此开关不写入偏好。
朝向线程以非阻塞方式读取，每轮最多处理 64 个数据报，采用最后一条有效姿态。端口冲突或接收错误会显示状态，
每秒重试一次。更换端口、监听范围、来源或停用头控都会关闭原套接字并清除回中参考。

每包只接受一条 28 字节的 [OSC 1.0 消息](https://opensoundcontrol.stanford.edu/spec-1_0.html)，
地址 `/ypr`，类型 `,fff`，三个有限的 float32 大端度数。地址和旋转语义按
[PoseBridge 的 Dolby Atmos Renderer 输出](https://github.com/SakuzyPeng/PoseBridge/blob/bfac1ecaa2a41ae8229b06253d0afde31d0b3f4a/docs/dolby.md)。
后／右／上基底中的世界到头部旋转 `Rz(-yaw) Ry(-pitch) Rx(roll)`，换基并取逆得到右／前／上基底中的
`Ry(roll) Rx(pitch) Rz(yaw)`。在四元数上做相对回中和平滑，保留俯仰极点，最后按播放器的 ZXY 顺序输出。

首包沿用发送端参考。仅在追踪有效时用 `R` 设本地参考，`H` 保持期间继续收包。消息没有采样时钟或序号，
以本机读到有效报文的时间计算超时。平滑默认 10 ms（0–50 ms），超时默认 100 ms（50–500 ms）。
相同角度的新报文也刷新渲染保活。超时后冻结已经呈现的姿态并停止保活，收到有效报文才恢复。
Windows 仅在有效追踪期间请求 1 ms 定时精度。使用方法见[操作手册](manual/head-tracking.md#osc-头追)。

## PoseBridge 内置设备头追

默认 `posebridge` feature 在 macOS/Windows 直接静态编入公开仓库的 `posebridge-core` 0.7，
锁定 Git 提交。选择内置 PoseBridge 来源时不运行 CLI、不加载 PoseBridge DLL，也不开放 OSC 端口。
`posebridge-device` 工作线程串行管理 Controller、只读检查和显式控制，GUI 只发命令。
扫描/寄存器操作/取消不会进入音频回调；最新姿态经头追线程复用 Scene setter 与 Windows 对象输出。

设备选择、安装轴、平滑与年龄阈值随设置保存；启动不访问传感器。Connect 先只读检查当前格式，
再读取 Euler 或原生四元数；检查结果为 Complete 后，设备线程仍须等待该任务收尾再配置并启动采集。
寄存器四元数为显式备用选项。首次安装轴必须由用户选择。
采集期间禁用设备写入，先 Disconnect，操作结束后手动 Connect。切换来源或系统空间模式停止采集。

PoseBridge 的 YXZ/XYZW 不是播放器的物理 ZXY/WXYZ。以其语义 Euler 进入现有四元数入口，
沿用 ±85° 俯仰工作范围。首帧/新会话/参考变化建立相对偏移，保持当前呈现朝向；Recenter 只改播放器参考。
5 ms 目标采集/控制周期、默认 10 ms 平滑（0–50 ms），诊断最多 10 Hz；Windows 定时请求限定在采集期间。
消费先检查 fresh 和接收后年龄（默认 100 ms，50–500 ms），再去重，宿主排队时间也计入。
失效后冻结已经呈现的朝向并停止平滑和渲染保活；同序号不能恢复。新鲜同角度采样仍提交，
使 Scene 的 tracking-active 低预缓冲不因听者暂时静止而超时。
设备时间、接收后年龄与运动到声音延迟不混用。普通追踪没有时钟同步或预测。打开 **增强追踪** 后由
`posebridge::enhancement` 用设备时间戳对齐两边时钟，再按同帧角速度做短时预测，见 [POSEBRIDGE-ENHANCEMENT.md](POSEBRIDGE-ENHANCEMENT.md)。

安装轴检查不访问设备，只读已呈现的姿态。一个物理动作绕单一头部轴旋转——点头绕 right、摇头绕 up、
侧倾绕 forward——而 mounting 正是把传感器轴映射到这三个头部方向，所以动作在姿态上转出的规范轴，
指出当前哪一项存着该动作真正使用的传感器轴，带符号取出即为该动作对应项的正确值；三个动作定出全部三项。
相对旋转取自动作起始姿态所在的机体系，结果不随听者当时朝向改变。低于 20°、主轴占比低于 0.85、
两项落在同一轴或三轴构成左手系一律拒绝，不取平均，也不自动写入；界面给出映射，由用户应用并重新连接。
检查结果绑定到实际连接的设备配置、worker request 与传感器 instance/session/reference epoch；
这些身份改变、停止追踪或切换来源时清除整组结果。当前设置与实际连接配置不一致时暂停检查，
避免应用映射后、重新连接前把旧姿态按新映射解释。重做动作在开始时清除该项，失败或取消不复用旧观测。
纯算术在 `src/posebridge/mounting.rs`，不受 `posebridge_input` 门控，测试在所有平台随 `cargo test` 运行。

设备操作结果保留发送/回读/观察到完成/持久化状态。设备角度参考自带 SAVE，恢复默认也保存；
其他操作不附加 SAVE。磁校准未明确结束时保留退出保护，取消写入不代表回滚。
退出检测与拦截在 `App::logic` 执行，窗口最小化或被遮挡时仍有效；需要处理设备操作时恢复窗口，
对话框只在 `App::ui` 绘制。等待设备操作结束期间，逻辑层持续请求更新。
校准精度、物理重连、掉电持久化与最终佩戴/听音效果须单独实机验收。

### WT901BLE68 安装映射记录（2026-09-20）

当前这台 WT901BLE68（BWT901BLECL5.0）的安装配置为 **Right = −Y、Forward = +X、Up = +Z**。
已核对播放器保存的 BLE／USB 配置，均采用同一映射，但仍按传输方式与设备标识分别保存。

- Player `Device.mounting`：`[-2, 1, 3]`。
- PoseBridge `Config.mounting`：`{"right": -2, "forward": 1, "up": 3}`。
- PoseBridge CLI：`--mount=-y,+x,+z`。

记录缘由是最初测试用单位映射下，点头表现为侧倾。此记录只对应当前安装方向，不作为该型号的通用默认值；
重新安装后应核对各轴方向。界面操作见[手册的 PoseBridge 部分](manual/posebridge.md)。

### 主观使用反馈（2026-09-20）

用户反馈：这台 WT901BLE68 在 **20 Hz** 下主观上已足够灵敏，**与 AirPods Max 有线模式相比也足够**。
该记录对应当前设备安装与回放链路，是主观使用评价，未包含毫秒级端到端延迟测量。

### 接入验证（2026-09-20）

- macOS：完整 workspace 回归通过（331 项，硬件/媒体/GPU 等条件测试另列），三种 feature 组合的 Clippy 通过；随后新增的面板布局回归也通过。
- Windows：完整 workspace 回归、完整/无默认功能/PoseBridge 独立组合的 Clippy 与 Release 构建通过。
- macOS Release `.app`：签名、系统动态依赖、内嵌许可、实际 VBAP/双耳 Scene 提交以及图形窗口 smoke 通过。
  界面检查覆盖来源选择、未连接禁用状态、可滚动设备页、USB 枚举和恢复原设置；没有请求新的蓝牙权限。
- 当前 Mac USB 实物：通过播放器设备工作线程只读检查并采集，主机观察约 9.94 Hz、每次交付一帧，符合原 10 Hz motion 配置。
  设备未输出时间字段，诊断保持缺失；没有写配置、校准、SAVE 或更改设备参考。停止后快照失效并释放连接。
- 真实设备只读测试为 ignored：显式提供 `MACINDECODE_POSEBRIDGE_DEVICE`（与设置中的 Device 相同的 JSON，含传输方式、设备标识、安装轴），
  再运行 `cargo test reads_a_selected_device_without_changing_its_configuration -- --ignored --nocapture`。
  测试只证明读取和停止，不证明佩戴轴向、校准精度或听音延迟。
- 仍待用户配合实机验收：播放器宿主的 BLE 权限/连接、Windows 当前 USB 实物、物理拔插/断电/超距/睡眠恢复、佩戴三轴方向、
  校准/保存/默认恢复的实际效果以及运动到声音的整体延迟。模拟器与软件回归不替代这些结果。

- 最终 Windows 带许可 Release：PE 仅导入系统库，原生安装检查通过；新构建与本机原安装版的窗口自检均为 ok、32 帧。
  严格图形运行依赖审计仍未通过：本机环境会载入 Microsoft D3DMappingLayers 的 DXIL.dll，以及 WinSxS 的 MSVCP90.dll；
  原安装版也触发相同的 MSVCP90 拒绝。保持既有依赖规则，未把窗口可运行等同于该主机已通过便携性审计。
  Windows 验证补丁已撤回，既有主线 checkout 恢复干净；构建缓存及检查日志保留。
