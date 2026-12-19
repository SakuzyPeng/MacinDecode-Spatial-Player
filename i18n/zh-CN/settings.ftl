## 统一设置窗口（src/app/settings_window.rs）。

settings-window-title = { -app-name } — 设置

## 四种渲染引擎。

engine-saf-hrtf = SAF HRTF
engine-room = 房间渲染器
engine-speakers = 扬声器 / 系统
engine-windows-passthrough = Windows 对象直通
engine-saf-hrtf-summary = 用 SOFA 数据集做自由场双耳渲染，不含房间反射。
engine-saf-hrtf-format = 立体声 · SOFA
engine-room-summary = 直达声、早期反射和混响，按房间的原生采样率渲染。
engine-room-format = 立体声 · MacinRender
engine-speakers-summary = 对象音频使用 SAF VBAP 或 Triple Balance。离散声道沿用源布局。
engine-speakers-format = 多声道 · 系统
engine-windows-passthrough-summary = 把对象和离散声道直接交给 Windows 空间音频。
engine-windows-passthrough-format = 对象 + LFE · WASAPI
engine-configure = 配置 →
engine-select = 选用此模式
engine-switch-to = 切换到{ $engine }

## 侧边栏。

settings-nav-render-mode = 渲染模式
settings-nav-output = 输出与模式
settings-nav-output-tag = 路由
settings-nav-windows-passthrough = 对象直通
settings-nav-headphones-pose = 耳机与头部姿态
settings-nav-headphones = 耳机补偿（HpTF）
settings-nav-headphones-bypassed = 旁路
settings-nav-head = 头部追踪
settings-nav-head-fixed = 固定
settings-nav-head-fixed-hint = 使用静态扬声器时暂停追踪
settings-nav-visual-section = 视觉
settings-nav-visual = 视觉与舞台

## 侧边栏底部的信号链卡片。

chain-title = 信号链
chain-no-output = 无音频输出
chain-discrete = 离散
chain-objects-lfe = 对象 + LFE
chain-stereo = 2 声道
chain-saf-hrtf = SAF HRTF → HpTF → 立体声输出
chain-room = 房间渲染器 → HpTF → 立体声输出
chain-speakers-discrete = 离散声道 → 系统空间音频
chain-speakers = 扬声器渲染 → 系统空间音频
chain-windows-discrete = 声道 → Windows 空间音频
chain-windows = 对象 + LFE → Windows 空间音频

## 窗口底部的状态条。

settings-status-room-pending = 房间更改待应用。继续播放后生效。
settings-status-preparing = 正在准备音频设置…
settings-status-current = 当前输出
settings-no-backend = 没有可用的播放后端

## 引擎页面。

settings-saf-hrtf-subtitle = 直接用 SOFA 数据集做自由场双耳卷积。与房间渲染器相互独立。
settings-room-subtitle = 独立的物理听音室声学渲染器（直达声 + 早期反射 + 后期混响）。替代 SAF HRTF。
settings-speakers-title = 扬声器 / 系统空间音频
settings-speakers-subtitle = 多声道扬声器床，交给系统空间化或多声道输出。
settings-windows-subtitle = 把对象和离散声道直接交给 Windows 空间音频，不经本地扬声器渲染或双耳卷积。
settings-windows-pipeline = 直通管线
settings-windows-pipeline-body = 动态对象槽位不足时，离散声道改用对应的静态扬声器。整个布局保持固定，播放器的头部追踪暂停，直到所有声道都能重新使用动态对象。
settings-windows-configure-head = 配置头部追踪 →
settings-headphones-title = 耳机补偿（HpTF）
settings-headphones-bypass = 旁路 HpTF
settings-headphones-bypass-ab = 旁路 HpTF（A/B）
settings-head-paused = 离散声道使用静态扬声器时，头部追踪暂停。追踪设置会保留。

## Windows 端点能力（输出与模式，仅 Windows）。

endpoints-title = Windows 端点能力
endpoints-none = 没有活动的输出端点。
endpoints-checking = 正在检查音频端点…
endpoints-system-default = { $device } · 系统默认
endpoints-max-dynamic = 最大动态对象数
endpoints-dynamic-unavailable = 无法获取动态对象容量
endpoints-active-format = 活动空间格式
endpoints-active-format-unavailable = 无法获取活动空间格式 · { $error }
endpoints-static-mask = 原生静态声道掩码
endpoints-static-7-1-4 = 7.1.4 静态声道
endpoints-static-8-1-4-4 = 8.1.4.4 静态声道
endpoints-supported = 支持
endpoints-not-supported = 不支持
endpoints-static-not-queried = 未查询静态扬声器能力

## 输出与模式页面。

output-title = 输出与渲染模式
output-subtitle = 选择播放使用的引擎，或配置当前引擎。
output-engine-section = 空间渲染引擎
output-policy-section = 后端策略
output-playback-mode = 播放模式
output-flow-section = 当前信号流
flow-decoder = 解码器
flow-saf-hrtf = SAF HRTF（自由场）
flow-hptf = 耳机 HpTF
flow-stereo-out = 立体声输出
flow-room = 房间渲染器（直达 + 早期 + 后期）
flow-discrete = 离散声道
flow-system-spatialiser = 系统空间化
flow-speaker-panner = 扬声器渲染
flow-windows = Windows 空间音频
flow-windows-objects = Windows 空间音频（对象 + LFE）
flow-wasapi = WASAPI 端点

## 设置搜索。
settings-search-hint = 搜索设置
settings-search-none = 没有与“{ $query }”匹配的设置。
settings-search-section = 分区
settings-search-matches = 设置项
