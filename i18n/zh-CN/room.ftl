## 房间渲染器页（src/app/room_settings.rs）以及它显示的房间几何准则（src/room_package.rs）。
## BS.1116-3、EBU Tech 3276、ITU-R、BS.2051 扬声器标签、SHA-256 和 SADIE II D1 是名称。
## 数字已按需要格式化，必要时带符号。

## 包。

room-notice-importing = 正在导入房间包…
room-notice-preparing-hrir = 正在准备 HRIR…
room-notice-imported = 已导入 { $name }
room-package-section = 房间包
room-builtin-badge = 内置 · 48 kHz
room-custom-badge = 自定义房间包
room-builtin-name = 均衡参考聆听室 v1
room-import = 导入…
room-open-folder = 打开文件夹
room-use-builtin = 使用内置
room-switch-note = 播放时也可以切换房间。
room-filter-package = 房间包
room-filter-hrir = SOFA、HRIR 或多距离索引
room-hrir = 房间 HRIR
room-hrir-builtin = 内置 SADIE II D1
room-hrir-default = 房间包默认
room-choose-hrir = 选择…
room-use-default = 用房间默认
room-hrir-accepts = 接受 SOFA、预处理的 HRIR 或多距离索引。

## 对象输入：对象直接进房间，还是先混到虚拟扬声器。

room-objects = 对象输入
    .hint = 直接渲染按每个对象的位置和距离计算房间声学。虚拟扬声器先用 Triple Balance 把对象混到固定扬声器，再由房间渲染成双耳声，头部锁定的对象也从扬声器发声。离散声道节目始终沿用音源自带的布局。切换会准备新的输出。
room-objects-direct = 直接渲染
    .note = 每个对象从自己的位置发声
room-objects-speakers = 虚拟扬声器
    .note = 对象先混到固定扬声器
room-objects-discrete = 离散声道沿用音源的 { $layout }
room-array = 虚拟扬声器
    .note = Triple Balance，只用于房间
    .hint = 扬声器站在房间包校准过的位置。这里的布局和「扬声器 / 系统」分开保存。
room-array-unused = 直接渲染时不使用
room-array-rate = 22.2 只能播放 48 kHz 的节目
room-array-detail = 虚拟扬声器 · { $layout }
room-array-step = 虚拟扬声器 { $layout }
room-stage = 舞台显示
    .note = 切换视图不改变声音
    .hint = 扬声器：混音后每只扬声器实际播放的声音，显示方式和离散声道节目相同。原始对象：对象在场景里的位置和电平。
room-stage-speakers = 扬声器
room-stage-objects = 原始对象
room-stage-menu = 显示虚拟扬声器

## 质量与比例。

room-quality = 房间质量
room-scene-unit = 场景单位
    .hint = 场景距离的一个单位在房间里对应多少米。
room-scale-automatic = 自动
    .note = 每个方向从听者映射到墙面，减去边界余量。
room-scale-short = 随房间大小自动换算
room-scale-fixed = 固定
    .note = 各方向使用同一距离，声源保持在墙内。
room-footer = 需要时音频会重采样到房间的原生采样率。更改房间采样率、质量、HRIR 或场景单位会准备新的输出。

## 早期与后期声场。

room-direct-only = 仅直达声（早期与后期均关闭）
room-overrides = { $count } 个声道单独设置
room-global-only = 所有声道跟随上面的电平
room-early = 早期反射
    .sub = 每次反弹与早期散射
    .hint = 每次反射的电平，相对于房间材质，最高到全反射。同时缩放房间的早期散射。
room-late = 后期声场
    .sub = 混响尾音能量
    .hint = 混响尾音电平，相对于房间包。
room-apply-levels = 应用电平
room-revert = 还原
room-reset-levels = 重置电平
room-levels-changed = 有未应用的改动
room-levels-changed-note = 应用后平滑过渡到新电平
room-levels-applied = 电平已应用
room-levels-applied-note = 改动会先留在这里，应用后才生效
room-per-channel = 按声道设置
room-link-lr = 左右联动
    .hint = 调整一侧，对称的另一侧自动跟随
room-bed-note = 离散声道和虚拟扬声器按 BS.2051 标签 · 直接渲染的对象跟随全局
# 半角括号让 7.1.4 和 9.1.6 的标签也能放进 104 点宽的按钮。
room-layout-tab = { $layout } ({ $channels } 声道)
room-layer-all = 全部
room-layer-mid = 中层
room-layer-upper = 上层
room-layer-bottom = 底层
room-overrides-note = 设置按 BS.2051 扬声器标签保存，各布局共用。LFE 不经过房间反射。
room-lfe-note = { $channels } 个全频 + { $lfe }
room-column-speaker = 扬声器
room-side-left = 左侧和中置
room-side-right = 右侧
room-column-early = 早期
room-column-late = 后期
room-reset-speaker = 把扬声器重置为单位增益

## 屏幕。

room-screen-mapping = 屏幕映射
    .note = 把以屏幕为参照的对象移到重放屏幕上
room-reproduction = 重放屏幕
    .hint = 观看节目所用的屏幕。以屏幕为参照的对象从参考屏幕移到它上面，其余对象位置不变。
room-reproduction-note = 观看节目所用的屏幕
room-reference = 参考屏幕
    .hint = 节目混音时对照的屏幕。标准是 ITU-R 参考：正前方、宽 58°、1.78:1。
room-reference-note = 节目混音时对照的屏幕
room-reference-standard = 标准 58°
room-reference-custom = 自定义
room-apply = 应用
room-copy-json = 复制为 JSON
    .hint = mradm.screen-config v1，即 MacinRender 的 --screen-config 选项读取的格式
room-not-applied = 尚未应用
room-screens-applied = 屏幕设置已应用
room-screens-match = 重放屏幕与参考屏幕一致，对象不会移动
room-screens-note = 只作用于以屏幕为参照的对象，应用时会准备新的输出
room-coordinates = 坐标
room-coordinates-note = 下面几项的单位
room-polar = 极坐标
room-cartesian = 直角坐标
room-aspect-ratio = 宽高比
    .hint = 宽度除以高度
room-azimuth = 方位角
    .hint = 屏幕中心的方位；正值在左
room-elevation = 仰角
    .hint = 屏幕中心的仰角；正值向上
room-distance = 距离
    .hint = 听者到屏幕中心的距离，以场景单位计
room-width = 宽度
    .angle = 从听者看去屏幕所跨的角度
    .along-x = 沿 X 方向，以场景单位计
room-x-hint = 屏幕中心的位置；正值在右
room-y-hint = 屏幕中心的位置；正值在前
room-z-hint = 屏幕中心的位置；正值向上
room-spans = 方位角 { $right }° 到 { $left }°，仰角 { $bottom }° 到 { $top }°

## 几何。

room-geometry-title = BS.1116-3 · EBU Tech 3276 房间几何
room-passed = 通过 { $passed } / { $total }
room-clears-walls = 不触及墙面
room-pulled = 被拉回（{ $count }）
room-unit-clear = 单位距离不受限
room-pulled-in = 被墙面拉回
room-dimensions = 尺寸
room-lwh = 长 × 宽 × 高
room-floor-area = 地面面积
room-volume = 容积
room-acoustic-volume = 声学容积
room-clearance = 余量
    .hint = 声源在该方向、最不利的方位角下，渲染器把它沿自身方向移入墙内之前能达到的最远距离。
room-details = 房间尺寸
room-geometry-only = 这里只看几何。衰减和早期反射应由房间包的声学报告说明；背景噪声、房间响应和聆听电平取决于耳机和你所在的房间。
room-unit-in-room = 场景单位在此房间中
room-ear-level = 耳朵高度
room-overhead = 正上方
room-unit-clears-every-wall = 在 { $metres } m 时，单位距离不触及任何墙面
room-unit-pulled = 在 { $metres } m 时，墙面会拉回单位距离：{ $directions }
room-unit-gain = 单位距离相对房间 { $reference } m 参考距离为 { $gain } dB
room-unit-gain-range = 单位距离相对房间 { $reference } m 参考距离为 { $far } 到 { $near } dB
room-unit-gain-title = 单位距离增益
room-automatic-reach = 自动：单位距离到达各面墙前 { $clearance } m 处
room-wall-front = 前
room-wall-back = 后
room-wall-left = 左
room-wall-right = 右
room-wall-up = 上
room-wall-down = 下

## 房间信息。

room-fact-room = 房间
room-published = ✓ 已发布预设 { $id }
room-not-published = 不是已发布的预设
room-fact-package-hint = 按 room.json 的 SHA-256 逐字节识别。清单固定了每个组件的哈希，渲染器加载房间时会逐一校验。
room-copy = 复制 SHA-256
room-fact-size = 尺寸
    .hint = 前后 × 左右 × 高度
room-fact-listener = 听者
    .hint = 从房间一角量起：前后、左右、高度
room-fact-floor-volume = 地面 · 容积
room-fact-absorption = 吸声
    .hint = 房间模型中每个表面吸收的早期反射能量比例，按八个频带平均。这是混合模型的参数，不是建筑材料。
room-treatment-regions = { $count } 个局部声学处理区域
room-uniform-absorption = 所有表面和频带均为 { $value }
room-surface-back = 后墙
room-surface-front = 前墙
room-surface-right = 右墙
room-surface-left = 左墙
room-surface-floor = 地面
room-surface-ceiling = 天花板
room-fact-calibration = 扬声器校准
room-fact-tm = 标称 Tm
    .hint = 0.25 · (V / 100 m³)^⅓，即 BS.1116-3 / EBU Tech 3276 容差范围的中心；区间取其中 200 Hz – 4 kHz 部分。这是房间包衰减的目标，不是测量值。

## 房间几何准则。

room-criterion-floor-area = 多声道房间地面面积 30–70 m²
room-criterion-height-ratios = l/h < 3 且 w/h < 3
room-criterion-integer = 没有任何比例落在整数 ±5 % 以内
room-criterion-centre = 听者位于左右中线上
room-criterion-near-integer = { $ratio } 与 { $integer } 相差 { $percent } %
room-criterion-off-centre = 偏离中线 { $metres } m

room-quality-short-light = 轻量
    .note = 滤波器更短，CPU 占用更低
room-quality-short-full = 完整
    .note = 完整的房间滤波器

room-unit-scale = 每单位对应的米数

room-matrix-layout = 矩阵布局
room-matrix-layer = 声道层
room-matrix-layer-note = 只筛选表里显示的声道

room-criteria = 参考几何判据
room-ratios = 尺寸比
room-heights = 高宽比
room-integer = 整数比
room-centre = 中线
