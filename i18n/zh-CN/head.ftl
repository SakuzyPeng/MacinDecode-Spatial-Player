## 设置窗口的头部追踪页（src/app.rs 的 draw_head_page）和场景标题栏里的头部圆盘
## （src/app/head_puck.rs）。AirPods 和 PoseBridge 是名称。

head-system = 头部朝向由系统空间化器控制
head-orientation = 头部朝向
head-euler = 朝向（欧拉角）
head-yaw = 偏航
head-pitch = 俯仰
head-roll = 翻滚
head-preset-left = 向左
head-preset-right = 向右
head-preset-up = 向上
head-preset-tilt = 歪头
head-recenter = 回中
head-drag-hint = 拖动调整偏航和俯仰 · Shift+拖动调整翻滚 · 双击回中

## 朝向来源：完整名称，然后是设置侧栏里的标签。

head-source-automatic = 自动 · AirPods / 手动
head-source-manual = 手动
head-source-airpods = AirPods
head-source-posebridge = PoseBridge 传感器
head-source-osc = OSC 头追（/ypr）
head-source-off = 固定朝向
head-tag-system = 系统
head-tag-automatic = 自动
head-tag-posebridge = PoseBridge
head-tag-osc = OSC
head-tag-off = 固定

## 头部预览的视角。

head-camera-iso = 斜角
head-camera-front = 正面
head-camera-side = 侧面
head-camera-top = 顶部

## 追踪器状态。

head-status-bridge-active = PoseBridge 追踪中
head-status-bridge-waiting = 请连接 PoseBridge 传感器
head-status-bridge-frozen = PoseBridge 数据过期 · 朝向已冻结
head-status-osc-waiting = 等待 OSC /ypr 数据
head-status-osc-active = OSC 追踪中
head-status-osc-frozen = OSC 数据超时 · 朝向已冻结
head-status-osc-busy = UDP 端口已占用 · 请更换端口
head-status-osc-error = OSC 接收失败 · 正在重试
head-status-fixed = 固定朝向
head-status-held = 朝向已保持
head-status-held-key = 朝向已保持 · 按 { $key } 恢复
head-status-system = 朝向由系统控制
head-status-manual = 手动朝向
head-status-airpods = AirPods 追踪中
head-status-waiting = 等待 AirPods · 使用手动
head-status-denied = 运动权限被拒绝 · 使用手动
head-status-disconnected = AirPods 不可用 · 使用手动
head-status-missing-bundle = AirPods 运动数据需要打包的应用 · 使用手动

## OSC 头部追踪

head-osc-note = 兼容 Dolby Atmos Renderer 的 /ypr 格式
head-osc-port = UDP 端口
head-osc-format = /ypr ,fff · 偏航、俯仰、翻滚（度）
head-osc-address = 监听地址
head-osc-network = 允许网络接收
head-osc-network-note = 本次运行期间监听所有 IPv4 接口
head-osc-network-hint = 仅在可信网络开启。发送端应填写这台电脑的局域网 IPv4 地址
head-osc-expiry = 超过这段时间未收到有效的 /ypr 报文时，保持当前朝向

## 头部追踪页内的 PoseBridge 状态。

head-bridge-output = 如需使用传感器追踪头部，请选择“{ mode-software-binaural }”或“{ mode-windows-passthrough }”
head-bridge-scanning = 正在搜索设备…
head-bridge-inspecting = 正在读取设备配置…
head-bridge-operating = 正在执行设备操作…
head-bridge-magnetic = 正在读取磁场 · 追踪已暂停
head-bridge-stopping = 正在结束操作…
head-bridge-failed = 设备操作失败

## 圆盘。角度已四舍五入到整度。

head-angles = 偏航 { $yaw }° · 俯仰 { $pitch }° · 翻滚 { $roll }°
head-puck-hint-turnable = 拖动转向 · 双击回中 · 右键选择来源
head-puck-hint-sensor = 双击让传感器回中 · 右键选择来源
head-puck-key-recenter = { $key } 回中
head-puck-key-hold = { $key } 保持
head-puck-key-turn = { $keys } 转向，按住 Shift 每次 1°
head-puck-key-arrows = 方向键转向，按住 Shift 每次 1°

head-view = 预览视角
head-status = 追踪状态
head-presets = 快捷姿态

head-preview-note = 调整听者预览的观察方向
head-manual-note = 拖动预览或滑条调整朝向
head-airpods-note = 使用耳机运动数据
head-fixed-note = 朝向固定在正前方

head-pose = 姿态
