## PoseBridge 内嵌工具（src/posebridge/ui.rs、ui/device.rs、ui/calibration.rs），以及它从
## posebridge 各模块取用的标签。PoseBridge、BLE、USB、SAVE、CALSW 和传感器寄存器名是名称。
## 设备和工作线程的错误、传感器库写出的操作记录保持原样。数字已格式化。

pb-tab-device = 设备配置
pb-tab-maintenance = 维护
pb-tab-magnetic = 磁力计校准
pb-tab-diagnostics = 诊断
pb-phase-idle = 未连接
pb-phase-tracking = 已连接 · 追踪中

## 追踪。

pb-listening-direction = 聆听方向
pb-mounting-check = 安装检查
pb-mounting-check-link = 安装检查 →
pb-age-enhanced = 从主机收到样本时开始计时。设备时钟映射可靠时，还会按采样时刻判断样本是否过期。固定链路延迟和音频延迟仍然未知。
pb-age-ordinary = 从主机收到样本时开始计时。BLE 可能成批送达样本。
pb-enhancement-normal = 普通追踪
pb-enhancement-warming = 正在预热传感器计时
pb-enhancement-predicting = 增强追踪
pb-enhancement-quiet = 增强 · 转动很少
pb-enhancement-missing-timestamp = 普通 · 设备时间戳不可用
pb-enhancement-missing-gyro = 普通 · 同帧角速度不可用
pb-enhancement-clock-unstable = 普通 · 设备时钟不稳定
pb-enhancement-inconsistent = 普通 · 陀螺仪与姿态不一致
pb-enhancement-impact = 普通 · 加速度超出预测范围
pb-enhancement-stale = 已冻结 · 运动数据过期
pb-enhancement-held = 朝向已保持

## 安装方向检查。

pb-mounting-intro = 三个下拉框无法告诉你哪个传感器轴指向哪里。动一动，每个动作都会说出它用了哪个轴。
pb-mounting-connect = 用当前设置连接传感器后才能检查
pb-stop = 停止
pb-start = 开始
pb-capturing = { $seconds } s · 绕 { $axis } 转了 { $degrees }° · { $clean }% 纯净
pb-seconds = { $seconds } s
pb-not-counted = 这个动作没有计入，请重做
pb-turned-correct = 绕 { $axis } 转动，正确
pb-turned-reversed = 绕 { $axis } 反向转动——动作做反了吗？
pb-turned-wrong = 绕 { $axis } 转动，而不是 { $expected }
pb-mounting-agrees = 三个动作都与当前安装方向一致
pb-mounting-describes = 这些动作对应的是 { $mounting }
pb-use-mounting = 使用这个安装方向
pb-use-mounting-note = 这只改变设置。断开后重新连接，传感器才会按它读取。
pb-refused-changed = 追踪或设备设置已改变。请重做全部三个动作。
pb-refused-small = 动作太小，无法读取。请幅度大一些再做一次。
pb-refused-mixed = 这次绕了不止一个轴。请一次只绕一个轴，再做一次。
pb-unresolved-incomplete = 请完成全部三个动作
pb-unresolved-not-an-axis = 有个动作给出的轴不是 X、Y 或 Z
pb-unresolved-same-axis = 两个动作给出了同一个传感器轴。请逐个重做。
pb-unresolved-left-handed = 这三个轴构成左手系。请检查动作方向后重做。
pb-motion-nod = 点头
pb-motion-shake = 摇头
pb-motion-tilt = 歪头
pb-motion-nod-instruction = 抬头向上看，然后回到水平
pb-motion-shake-instruction = 转头向左看，然后回到正中
pb-motion-tilt-instruction = 把头歪向右肩，然后回正
pb-angle-pitch = 俯仰
pb-angle-yaw = 偏航
pb-angle-roll = 翻滚
pb-axis-right = 右
pb-axis-right-short = 右
pb-axis-forward = 前
pb-axis-forward-short = 前
pb-axis-up = 上
pb-axis-up-short = 上
pb-choose-axis = 选择轴

## 操作进行中时关闭。

pb-close-title = 退出前先完成设备操作
pb-close-magnetic = 磁场校准可能仍在进行。退出前请结束它；结束不会保存校准。
pb-end-and-quit = 结束校准并退出
pb-close-waiting = 正在等待设备操作。取消不会撤销已发送的命令。
pb-cancel-and-quit = 取消操作并退出
pb-return = 返回播放器

## 格式与命令。

pb-format-euler = 运动 / 欧拉角
pb-format-timestamp-euler = 时间戳 + 欧拉角
pb-format-timestamp-quaternion = 时间戳 + 四元数
pb-format-gyro-quaternion = 时间戳 + 陀螺仪 + 四元数
pb-format-full-inertial = 时间戳 + 加速度 + 陀螺仪 + 四元数 · 20 Hz
pb-format-unknown = 未知的当前格式
pb-command-algorithm = 更改融合算法
    .effect = 切换六轴 / 九轴融合，可能改变参考方向。会验证回读；不发送 SAVE。
pb-command-zero-yaw = 设备偏航归零
    .effect = 需要六轴模式，播放器不会自动切换。改变传感器参考，不发送 SAVE。
pb-command-zero-yaw-short = 偏航归零
pb-command-angle-reference = 设置设备角度参考并保存
    .effect = 设置传感器的角度参考，并且发送 SAVE。参考精度和断电后是否保留需要另行验证。
pb-command-angle-reference-short = 设置并保存
pb-command-accel = 校准加速度计
    .effect = 保持传感器水平且静止。观察到开始 / 完成并不能验证精度。不发送 SAVE。
pb-command-accel-short = 校准加速度计
pb-command-mag-start = 开始磁场校准
    .effect = 在已打开的会话中开始磁场校准。它会一直运行到你结束为止，期间请把头戴设备转过每个方向。不发送 SAVE。
pb-command-mag-stop = 结束磁场校准
pb-command-save = 保存当前设备设置
    .effect = 向所选传感器发送 SAVE。命令已发送不代表断电后一定保留。
pb-command-save-short = 保存设置
pb-command-reset = 恢复设备默认值并保存
    .effect = 恢复并保存设备默认值。这会替换传感器配置；回读只验证已知字段。
pb-command-reset-short = 恢复默认
pb-command-other = 应用设备设置
    .effect = 在所选传感器上执行这项操作。

## 操作记录与诊断。值按传感器库的报告原样显示。

pb-unknown = 未知
pb-operation-source = 来源：{ $source } · 操作 { $id }
pb-operation-flags = 已发送：{ $sent } · 回读：{ $readback } · 观察到完成：{ $completion }
pb-operation-persistence = 持久性：{ $persistence }
pb-sensor-processing = 传感器处理
pb-connection-details = 连接详情
pb-attitude = 传感器姿态：{ $source }
pb-unavailable = 不可用
pb-gyro = 头部 X/Y/Z 陀螺仪：{ $x }，{ $y }，{ $z } °/s
pb-acceleration = 头部 X/Y/Z 加速度：{ $x }，{ $y }，{ $z } g
pb-clock = 时钟就绪：{ $ready } · 漂移 { $drift } ppm
pb-excess = 估计的额外滞留：{ $milliseconds } ms
pb-prediction = 预测：{ $milliseconds } ms / { $degrees }° · 陀螺仪残差 { $residual }°
pb-motion-samples = 运动样本：{ $samples } · 为呈现合并：{ $combined } · 历史溢出：{ $overruns }
pb-clock-note = 时钟映射无法测量未知的最小链路 / 融合延迟，也无法测量音频输出延迟。
pb-host-age = 距主机收到样本已过 { $milliseconds } ms
pb-acquisition = 采集：{ $state }
pb-samples = 样本：{ $rate } Hz · 本次会话 { $count } 个
pb-deliveries = 主机送达：{ $rate } Hz · 共 { $total } 次 · 每次最多 { $frames } 帧
pb-reconnects = 重连：{ $reconnects } · 无效姿态：{ $invalid }
pb-sample-clock = 采样时钟：{ $kind } · { $milliseconds } ms · 纪元 { $epoch }
pb-sample-time-unavailable = 设备采样时间：不可用
pb-device-time-note = 设备时钟未与主机同步。接收后经过的时长不含传感器、USB/BLE 和音频延迟。
pb-configuration-valid = 配置观测有效：{ $valid } · 固件 { $firmware }
pb-no-device-accessed = 尚未访问任何设备

## 连接栏与“设备”页。

pb-no-device-selected = 未选择设备
pb-disconnect = 断开
pb-close-session = 关闭会话
pb-cancel-operation = 取消操作
pb-connect = 连接
pb-magnetic-active = 磁场校准可能正在进行
pb-end-calibration = 结束校准
pb-choose-output = 请在头部追踪中选择 PoseBridge 和支持追踪的输出模式。
pb-choose-sensor-and-mounting = 请选择传感器，并在“设备配置”中设置安装方向。
pb-sensor = 传感器
pb-bluetooth = 低功耗蓝牙
pb-usb = USB 串口
pb-scan = 扫描
pb-choose-device = 选择设备
pb-remembered = 记住的设备：{ $device }
pb-baud = 波特率
pb-baud-note = 与传感器的设置一致
pb-ble-throughput = 更高的 BLE 吞吐量
pb-ble-throughput-note = 需要 Windows 11 或更新的系统
pb-mounting = 安装方向
pb-mounting-axes = 分别指向头部右方、前方和上方的传感器轴
pb-mounting-right-handed = 三个轴须组成右手系
pb-acquisition-section = 采集
pb-input-automatic = 读取当前数据流格式
pb-input-automatic-short = 数据流
pb-input-registers = 轮询四元数寄存器
pb-input-registers-short = 寄存器
pb-next-connection = 更改在下次连接时生效
pb-stream = 数据流
pb-sample-rate = 采样率
pb-output-format = 输出格式
pb-fusion = 融合
pb-nine-axis = 九轴
pb-six-axis = 六轴
pb-fusion-note = 九轴还会使用磁力计。应用某种模式可能改变传感器的参考方向。
pb-enhanced-data = 增强追踪数据
pb-keeps-rate = { $format } · 保持所选采样率
pb-prepare-enhanced = 准备增强数据
pb-prepare-note = 暂存格式和采集方式，应用后生效。
pb-read-settings = 读取设置
pb-discard-edits = 放弃编辑
pb-apply-changes = 应用更改
pb-pending = { $count } 项待应用
pb-device-value = ✓ 设备值
pb-pending-change = • 待应用的更改
pb-read-to-edit = 先读取设置再编辑
pb-disconnect-to-apply = 先在上方断开连接再应用
pb-apply-note = 应用会写入并验证；Flash 保存是单独的一步
pb-readback-title = 回读通过
pb-step-reading = 正在读取当前设置
pb-step-verifying = 正在验证全部设置
pb-step-verified = 全部设置已验证
pb-setting-rate = 采样率
pb-setting-format = 输出格式
pb-setting-fusion = 融合模式

## 维护。

pb-saved-settings = 已保存的设备设置
pb-calibration-reference = 校准与参考
pb-saved-note = 写入传感器保存的设置
pb-calibration-note = 不会写入闪存
pb-magnetic-calibration = 磁场校准…
pb-magnetic-own-page = 有单独的页面，运行时会读取磁场
pb-confirm = 确认操作
pb-confirm-device = 设备
pb-confirm-effect = 说明
pb-cancel = 取消

## “磁场”页。

pb-mag-session = 磁场会话
pb-mag-before = 校准前
pb-mag-during = 校准中
pb-mag-after = 校准后
pb-mag-opening = 正在打开会话并读取传感器…
pb-mag-starting = 正在开始校准 · 通过回读验证…
pb-mag-ending = 正在结束校准 · 通过回读验证…
pb-mag-end-only = 运行期间唯一可做的操作是结束，而且它不会超时：退出会等待经回读验证的结束。
pb-mag-external = 传感器正在校准，但不是这个会话启动的
pb-mag-external-note = 它自己的流程或其他程序正在改变它的校准，所以之前的扫描都已丢弃：它们描述的是校准前的设备。
pb-mag-external-end = 在这里结束也会结束那次校准。
pb-mag-no-fresh = 没有新的读数到达。
pb-mag-fill-grid = 转动头戴设备，直到网格填满。校准带来的变化将以这次扫描为基准判断。
pb-mag-without-before = 不做这一步就开始，校准后的扫描将没有可比较的对象。
pb-mag-start = 开始校准…
pb-mag-turn-slowly = 把传感器装在头戴设备上，离钢材和电子设备一米以上，慢慢转过每个方向。
pb-mag-end-verified = 结束已通过回读验证
pb-mag-end-unverified = 传感器报告校准已结束，但不是经由这个会话验证的结束。
pb-mag-sweep-again = 再扫描一次网格：只有结束之后的读数才能说明校准改变了什么。
pb-mag-save-sent = SAVE 已发送。断电后能否保留未经验证。
pb-mag-nothing-saved = 尚未保存任何内容。
pb-mag-again = 再校准一次…
pb-mag-then-check = 然后连接传感器，确认预览中的聆听方向稳定。离散度只说明读数彼此一致。
pb-mag-headset-axes = 网格和每条提示都按头戴设备的轴绘制，所以安装方向错了，每一条都会指错方向。
pb-mag-check-mounting = 前往安装检查
pb-mag-still-active = { $device } 上的校准可能仍在进行。打开会话以观察并在那里结束它，或在上方栏中结束。
pb-mag-closing = 正在关闭会话…
pb-mag-closing-note = PoseBridge 会先结束这个会话启动的校准，再释放传感器。
pb-mag-failed = 会话失败。
pb-mag-closed = 会话已关闭。
pb-mag-cleanup-ended = 关闭时结束了这个会话启动的校准：
pb-mag-cleanup-tried = 关闭时尝试结束这个会话启动的校准：
pb-mag-end-once-more = 请在上方栏中再结束一次校准：只有经回读验证的结束才会清除这条警告。
pb-mag-sweep-summary = { $sweep } · { $covered } / { $cells } 个方向 · 离散度 { $spread }
pb-mag-centre-suffix = 中心偏移 { $offset }
pb-mag-open = 打开磁场会话
pb-mag-waiting = 正在等待上一个操作完成。
pb-mag-choose-sensor = 请在听众预览旁选择传感器。
pb-mag-mounting-first = 先设置传感器安装方向：校准提示按头戴设备的轴绘制。
pb-mag-explain = 磁场会话会在你转动头戴设备时读取传感器报告的磁场，并画出读数来自哪些方向。
pb-mag-explain-tracking = 整个会话期间头部追踪会停止，聆听方向保持在原处。
pb-mag-explain-runs = 校准会一直运行到你结束为止。不会超时，退出会等待经回读验证的结束。
pb-mag-explain-saving = 不会自动保存。保存是结束之后单独的一步，由你确认。
pb-mag-prepare = 准备
pb-mag-prepare-headset = 把传感器留在头戴设备上。扬声单元的磁体会一并校准进去；单独校准的话，重新装上后又会不准。
pb-mag-prepare-hands = 取下头戴设备，拿在手里慢慢转动。用脖子转能到达的方向太少。
pb-mag-prepare-distance = 离钢制家具、显示器支架、音箱、手机和笔记本电脑一米以上，否则它们会被当作地磁场校准进去。
pb-mag-marker = 标记表示头戴设备看到的磁场，所以它与头戴设备反向移动。按文字提示把它移进带框的格子。
pb-mag-every-direction = 这次扫描已读取了每个方向。
pb-mag-collecting = 正在收集读数：已有 { $readings } 个。请慢慢转动。
pb-mag-coverage = { $covered } / { $cells } 个方向 · { $readings } 个读数
pb-mag-not-progress = 覆盖只表示哪些方向已有读数，不能判断校准是否成功。
pb-mag-spread = 离散度
pb-mag-spread-before = 校准前离散度
pb-mag-spread-after = 校准后离散度
pb-mag-centre-title = 中心偏移
pb-mag-no-centre = 还没有中心：读数接近同一平面。请再绕另一个轴转动。
pb-mag-no-before = 这次校准之前没有扫描，所以这次扫描没有可比较的对象。
pb-mag-compare-when = 校准前后都读完每个方向后才能比较：校准前 { $before } / { $cells }，校准后 { $after } / { $cells }。
pb-mag-centre-change = 中心偏移 { $before } → { $after }
pb-mag-centres-note = 中心说明设备自身的输出是否改变：偏移变小就说明改变了。只有改变了，离散度才可比较。
pb-mag-units-unavailable = 单位不可用（{ $error }）：读数以计数值表示。方向和离散度不受影响。
pb-mag-dropped = 有 { $count } 个读数在播放器读取之前就被丢弃了。
pb-mag-latest = 最新 |B| { $field }
pb-mag-sensor-type = 磁力计类型 { $kind }
pb-mag-no-device = 无设备
pb-mag-counts = 计数
## 网格的列标签：磁场来自头戴设备的哪个方向。
pb-mag-back = 后
pb-mag-left = 左
pb-mag-forward = 前
pb-mag-right = 右
## 扫描的下一条提示，针对拿在手里的头戴设备。
pb-next-nod-up = 把它的前端向上翻
pb-next-nod-down = 把它的前端向下翻
pb-next-shake-left = 把它向它的左边转
pb-next-shake-right = 把它向它的右边转
pb-next-tilt-right = 把它向它的右侧滚转
pb-next-tilt-left = 把它向它的左侧滚转

pb-switch-source = 切换至 PoseBridge →
pb-tools = PoseBridge 工具
pb-connection = 连接方式
pb-connection-note = 更改后需要重新选择设备
pb-check-result = 检查结果
pb-retry = 重测
pb-pending-test = 待检查
pb-link-data = 链路遥测
pb-measured = 实测速率
pb-age = 接收后时间
pb-lead = 预测超前
pb-drift = 时钟漂移
pb-settings-action = 设备设置
pb-reset-check = 重置检查
pb-reports = 操作记录
pb-enhance-short = 增强追踪
    .hint = 在可靠时使用匹配的时间戳和陀螺仪。
pb-smoothing-short = 平滑滤波
pb-expiry-short = 超龄冻结
pb-guide = 先完成下方的设备配置

pb-angular-velocity = 角速度
pb-accel-label = 加速度
pb-delivery-label = 主机交付
pb-time-label = 样本时钟

pb-mag-directions = 方向覆盖
pb-mag-target = 下一步动作
pb-mag-environment = 周围环境
pb-mag-waiting-field = 等待磁场读数
pb-mag-box = 目标方向
pb-mag-point = 当前磁场指向
pb-mag-follow = 按提示转动耳机，让方点进入目标框
pb-mag-spread-hint = 越低表示场强越一致

pb-mag-save-short = 保存到设备…

pb-angle-reference = 角度参考
pb-reference-warning = 改变传感器参考方向并保存到设备
pb-fusion-summary = 九轴会用到磁力计
