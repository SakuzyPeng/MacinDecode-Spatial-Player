## 舞台的“诊断”页签（src/app/diagnostics.rs），界面与复制出的文字共用。
## 容器名称（raw AC-4、ISO BMFF、APAC / CAF……）、端点名称、Atmos 辅助状态和输出错误
## 是解码器和输出给出的数据，保持原样。

diag-title = 播放诊断

## 内容追踪。

diag-content-tracking = 内容追踪
diag-scene-head = 场景固定 / 头部相对
diag-unspecified = 未指定 · 按场景默认
diag-unsupported = 不支持 · 回退为场景固定
diag-issue = 对象 { $element }：{ $issue }
diag-issue-reserved-operation = 保留的耳机操作模式 { $value }
diag-issue-reserved-object = 保留的对象耳机模式 { $value }
diag-issue-missing-global = 缺少全局追踪控制
diag-issue-unbound = 没有关联的音频组
diag-issue-conflicting = 音频组指定了相互冲突的内容策略
diag-issue-unknown = 无法识别的内容追踪策略

## 解码器。

diag-section-decoder = 解码
diag-container = 容器
diag-not-connected = 未连接
# DecodeContainer::Generated：演示是合成的，不是解码结果。
diag-container-demo = 内置演示
diag-decoder-session = 解码会话
diag-scene-elements = 场景元素
diag-scene-elements-value = { $objects } 个对象 + { $lfe } 个 LFE
diag-decoded = 已解码 AU / 帧
diag-scene-buffer = 场景缓冲

## 输出。

diag-section-output = 输出
diag-backend-policy = 后端策略
diag-spatial-stream = 空间流
diag-endpoint = 端点
diag-dynamic-objects = 动态对象
diag-dynamic-objects-value = 活动 { $active } / 预留 { $reserved } / 上限 { $max }
diag-scene-objects = 场景对象
diag-scene-objects-value = 活动 { $active } / 共 { $total }
diag-clock = 播放时钟
diag-queued = 输出队列帧数
diag-not-reported = 未报告
diag-playhead = 播放位置（帧）
diag-render-updates = 渲染更新 / 帧
diag-object-buffers = 对象缓冲 / 位置
diag-underruns = 欠载
diag-atmos-helper = Atmos 标签辅助

## 输出阶段。

diag-phase-unavailable = 不可用
diag-phase-idle = 空闲
diag-phase-initializing = 正在初始化
diag-phase-ready = 就绪
diag-phase-playing = 正在播放
diag-phase-paused = 已暂停
diag-phase-ended = 流已结束
diag-phase-failed = 失败

## 播放时钟。

diag-clock-unknown = 不可用
diag-clock-callback = 回调估计
diag-clock-system-media = 系统媒体时钟
diag-clock-preview = 场景预览时钟

## 所选策略的输出方式，在对应一行的悬停提示里。

diag-availability-automatic = Windows 对象直通 / macOS 系统空间音频
diag-availability-windows = 动态对象、离散扬声器和一个静态 LFE
diag-availability-system = 通过系统空间化器输出扬声器床
diag-availability-binaural = 用 SAF HRTF 或房间渲染器输出立体声耳机信号
diag-error = 错误：{ $error }
