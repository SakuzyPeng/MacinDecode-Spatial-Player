## 主窗口（src/app.rs）：标题栏、场景、电平表和播放控制。

## 标题栏。

header-output-device = 输出设备
header-audio-settings = 音频设置
header-visual-settings = 视觉设置
header-demo = 演示
header-about = 关于
device-system-default = 系统默认
device-system-default-with = 系统默认 · { $device }
device-output-unavailable = 空间音频输出不可用
device-preferred-unavailable = 首选设备不可用 · { $device }
device-default-suffix = { $device } · 默认
device-static-dynamic = { $fixed } 个静态 + { $dynamic } 个动态 · 朝向固定
device-dynamic-slots = 可用动态对象槽位 { $slots } 个
device-select-scene = 选择已解码的场景后启用
device-default-too-small = 系统默认设备无法提供 { $required } 个动态对象
device-too-small = 需要 { $required } 个动态对象，此端点只提供 { $available } 个

## 界面上的播放模式名称。后端在自己的线程上写的文字保留英文标签。

mode-automatic = 自动
mode-windows-passthrough = Windows 对象直通
mode-system-spatial = 系统空间音频
mode-software-binaural = 软件双耳
mode-automatic-short = 自动
mode-windows-passthrough-short = 对象直通
mode-system-spatial-short = 系统空间
mode-software-binaural-short = 软件双耳

## 左侧来源栏。

sidebar-source = 来源
sidebar-bitstream-info = 位流信息
sidebar-loading-playlist = 正在载入播放列表…
sidebar-retry = 重试

## 场景标题行。

scene-title = 对象场景
scene-stand-up = 站起
scene-sit-down = 坐下
scene-panel = 面板
scene-panel-hint = 显示或隐藏歌词检查面板
scene-export-short = 导出…
scene-export = 导出视频…
scene-diagnostics = 播放诊断
scene-options-warning = 场景选项 · 输出兼容性警告
scene-options = 场景选项和诊断
scene-recenter = 回中
scene-recenter-hint = 重设聆听朝向
scene-fallback-objects = { $count } 个对象使用场景固定回退 · 见诊断
scene-head-unsupported = 当前输出无法让单个声音跟随头部。
scene-use-binaural = 改用软件双耳

## 场景标题旁的参考系计数。

count-scene = 场景固定
count-scene-short = 场景
count-scene-hint = 当前播放位置固定在场景中的对象，包括未指定策略和按场景固定回退的对象。包括超出显示上限的对象，不含 LFE。
count-head = 头部锁定
count-head-short = 头部
count-head-hint = 当前播放位置使用头部相对策略的对象。包括超出显示上限的对象，不含 LFE。
count-silent = 静音
count-silent-hint = 在所选电平窗口内，增益后样本持续为零的对象。只计入视图能画出的对象，不含 LFE。它们的增益环仍留在地面上。

## 舞台。

stage-more-not-shown = 另有 { $count } 个未显示
camera-iso = 等轴
camera-top = 顶视
camera-back = 后视
camera-side = 侧视
camera-listener = 听者
camera-listener-hint-turns = 拖动画面转头，声音跟着转。松手保持朝向，双击回正
camera-listener-hint-tracking = 镜头跟随头部。拖动调整视角，声音继续跟随传感器。双击重新对齐头部
camera-listener-hint-view = 拖动调整视角，松手保持朝向。双击回正
camera-reset = 重置
camera-next-hint = 按 { $key } 换到下一个视角
camera-view = 视角
camera-to-perspective = 切换到透视投影
camera-to-orthographic = 切换到正交投影

## 舞台上方的指标条。

metric-objects = 对象
metric-presentation = 呈现 { $index }
metric-lfe = LFE
metric-lfe-channel = 声道 0
metric-position = 位置
metric-position-ready = 就绪
metric-position-wait = 等待
metric-oamd-pending = 等待 OAMD
metric-updates = 帧内更新 { $count } 次
metric-buffer = 缓冲
metric-buffer-offline = 场景 FIFO 未运行
metric-buffer-frames = { $buffered } / { $capacity } 帧
phase-unavailable = 不可用
phase-idle = 空闲
phase-opening = 正在打开
phase-seeking = 正在定位
phase-buffering = 正在缓冲
phase-ready = 就绪
phase-end-of-stream = 已到结尾
phase-failed = 失败

## 电平表。

bank-title = 电平表
bank-unit-hint = 当前显示{ $current }

    点击切换为{ $other }
bank-fast = dBFS，30 ms 窗口，带表头动态——与场景显示的读数相同。
bank-momentary = LUFS-M，场景和电平表使用 400 ms 瞬时声道响度。
bank-legend = 刻度 = 增益 · 线 = 峰值 · 红色 = 削波
bank-nothing = 没有正在播放的内容
bank-beyond-limit = 另有 { $count } 个超出显示上限
bank-lfe-hint = { $name } · 独立低频声道
bank-row-channel = 声道 { $label } · 元素 { $element }
bank-row-object = 对象 { $label } · 元素 { $element }
bank-row-levels = 峰值 { $peak } { $unit } · 增益 { $gain } dB
bank-row-clipped = 已削波：有样本达到满刻度

## 播放控制。

transport-previous = 上一项
transport-next = 下一项
transport-backward = 后退 5 秒
transport-forward = 前进 5 秒
transport-play = 播放
transport-pause = 暂停
transport-mute = 静音
transport-unmute = 取消静音
transport-volume = 音量：{ $percent }%
transport-openjoc-hint = 实验性第三方 E-AC-3 解码器
transport-play-once = 播放一次
transport-play-once-hint = 演示播放一次后停止
playback-sequential = 顺序播放
playback-repeat-one = 单曲循环
playback-repeat-all = 列表循环
playback-shuffle = 随机播放
playback-sequential-hint = 列表播放一遍后停止
playback-repeat-one-hint = 重复当前项
playback-repeat-all-hint = 重复整个播放列表
playback-shuffle-hint = 随机选择另一项
