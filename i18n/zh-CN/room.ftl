## 房间渲染器页（src/app/room_settings.rs）以及它显示的房间几何准则（src/room_package.rs）。
## BS.1116-3、EBU Tech 3276、ITU-R、BS.2051 扬声器标签、SHA-256 和 SADIE II D1 是名称。
## 数字已按需要格式化，必要时带符号。

## 包。

room-notice-importing = 正在导入房间包…
room-notice-preparing-hrir = 正在准备 HRIR…
room-notice-imported = 已导入 { $name }
room-package-section = 房间包与 HRIR
room-builtin-badge = 内置 · 48 kHz
room-custom-badge = 自定义房间包
room-builtin-name = 均衡参考聆听室 v1
room-import = 导入房间包…
room-open-folder = 打开房间文件夹
room-use-builtin = 使用内置房间
room-switch-note = 播放时也可以切换房间。
room-filter-package = 房间包
room-filter-hrir = SOFA、HRIR 或多距离索引
room-hrir = 房间 HRIR
room-hrir-builtin = 内置 SADIE II D1
room-hrir-default = 房间包默认
room-choose-hrir = 选择 HRIR…
room-use-default = 使用房间默认
room-hrir-accepts = 接受 SOFA、预处理的 HRIR 或多距离索引。

## 质量与比例。

room-quality = 房间质量
room-quality-light = 轻量声学（负载较低）
    .note = 用更短的滤波器和更少的早期反射降低 CPU 占用。
room-quality-realtime = 完整声学（负载较高）
    .note = 完整的房间滤波器，反射分批更新。
room-scene-section = 场景单位与房间几何
room-scene-unit = 场景单位
    .hint = 场景距离的一个单位在房间里对应多少米。
room-reset = 重置
room-scale-automatic = 自动
    .note = 每个方向从听者映射到墙面，减去边界余量。
room-scale-fixed = 固定
    .note = 各方向使用同一距离，声源保持在墙内。
room-footer = 需要时音频会重采样到房间的原生采样率。更改房间采样率、质量、HRIR 或场景单位会准备新的输出。

## 早期与后期声场。

room-levels-section = 早期与后期声场控制
room-direct-only = 仅直达声（早期与后期均关闭）
room-overrides = { $count } 个声道覆盖
room-global-only = 仅全局
room-global-fields = 全局声场
    .note = 可直接关闭任一声场做干声试听，或在 -30..+6 dB 内微调
room-early = 早期反射
    .sub = 每次反弹与早期散射
    .enable = 启用早期反射
    .hint = 每次反射的电平，相对于房间材质，最高到全反射。同时缩放房间的早期散射。
room-late = 后期声场
    .sub = 混响尾音能量
    .enable = 启用后期声场
    .hint = 混响尾音电平，相对于房间包。
room-apply-levels = 应用电平
room-revert = 还原
room-reset-levels = 重置电平
room-per-channel = 按声道设置早期 / 后期
room-link-lr = 联动左右成对声道
    .hint = 调整左侧或右侧扬声器时，自动镜像到对称的另一侧。
room-bed-note = 床层扬声器按 BS.2051 标签 · 动态对象跟随全局
# 半角括号让 7.1.4 和 9.1.6 的标签也能放进 104 点宽的按钮。
room-layout-tab = { $layout } ({ $channels } 声道)
room-layer-all = 全部
room-layer-mid = 中层
room-layer-upper = 上层
room-layer-bottom = 底层
room-overrides-note = 覆盖按 BS.2051 扬声器标签保存（各布局共用）。LFE 不经过房间反射。
room-lfe-note = { $layout } · { $channels } 个全频 + { $lfe }
room-speaker-table = 扬声器表
room-column-speaker = 扬声器
room-column-early = 早期
room-column-late = 后期
room-column-reset = 重置
room-reset-speaker = 把扬声器重置为单位增益

## 屏幕。

room-screen-mapping = 屏幕映射
    .note = 把以屏幕为参照的对象移到重放屏幕上
room-reproduction = 重放屏幕
    .hint = 观看节目所用的屏幕。以屏幕为参照的对象从参考屏幕移到它上面，其余对象位置不变。
room-reference = 参考屏幕
    .hint = 节目混音时对照的屏幕。标准是 ITU-R 参考：正前方、宽 58°、1.78:1。
room-reference-standard = 标准（ITU-R 58°）
room-reference-custom = 自定义
room-apply = 应用
room-copy-json = 复制为 JSON
    .hint = mradm.screen-config v1，即 MacinRender 的 --screen-config 选项读取的格式
room-not-applied = 尚未应用。
room-screens-match = 重放屏幕与参考屏幕一致，对象不会移动。
room-screens-note = 只作用于以屏幕为参照的对象。屏幕在一个输出内固定，所以应用时会准备新的输出。
room-coordinates = 坐标
room-polar = 极坐标
room-cartesian = 直角坐标
room-aspect-ratio = 宽高比
    .hint = 宽度除以高度。
room-azimuth = 方位角
    .hint = 屏幕中心的方位；正值在左。
room-elevation = 仰角
    .hint = 屏幕中心的仰角；正值向上。
room-distance = 距离
    .hint = 听者到屏幕中心的距离，以场景单位计。
room-width = 宽度
    .angle = 从听者看去屏幕所跨的角度。
    .along-x = 沿 X 方向，以场景单位计。
room-x-hint = 屏幕中心的位置；正值在右。
room-y-hint = 屏幕中心的位置；正值在前。
room-z-hint = 屏幕中心的位置；正值向上。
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
room-details = 房间几何详情
room-geometry-only = 这里只看几何。衰减和早期反射应由房间包的声学报告说明；背景噪声、房间响应和聆听电平取决于耳机和你所在的房间。
room-unit-in-room = 场景单位在此房间中
room-ear-level = 耳朵高度
room-overhead = 正上方
room-unit-clears-every-wall = 在 { $metres } m 时，单位距离不触及任何墙面
room-unit-pulled = 在 { $metres } m 时，墙面会在 { $directions } 方向拉回单位距离
room-clear-up-to = 最远可到 { $reaches }
    .hint = 声源在该方向、最不利的方位角下，渲染器把它沿自身方向移入墙内之前能达到的最远距离。
room-unit-gain = 单位距离相对房间 { $reference } m 参考距离为 { $gain } dB
room-unit-gain-range = 单位距离相对房间 { $reference } m 参考距离为 { $far } 到 { $near } dB
room-automatic-reach = 自动：单位距离到达各面墙前 { $clearance } m 处
room-wall-front = 前
room-wall-back = 后
room-wall-left = 左
room-wall-right = 右
room-wall-up = 上
room-wall-down = 下

## 房间信息。

room-fact-room = 房间
room-fact-package = 房间包
    .hint = 按 room.json 的 SHA-256 逐字节识别。清单固定了每个组件的哈希，渲染器加载房间时会逐一校验。
room-published = ✓ 已发布预设 { $id }
room-not-published = 不是已发布的预设
room-copy = 复制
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
room-quality-short-full = 完整

room-unit-scale = 米/单位

room-matrix-layout = 矩阵布局
room-matrix-layer = 显示声道层

room-acoustics = 标称 Tm 与吸声
room-criteria = 参考几何判据
room-ratios = 尺寸比
room-heights = 高宽比
room-integer = 整数比
room-centre = 中线
