## 侧栏的位流卡片和“位流详情”窗口（src/bitstream_ui.rs）。
## 详情表里的字段名是 ETSI / 容器术语，保持英文。

bitstream-window-title = MacinDecode 位流详情
bitstream-select-item = 选择一个播放列表项目
bitstream-inspecting = 正在检查位流…
bitstream-failed = 检查失败
bitstream-retry = 重试
bitstream-details = 详情…
bitstream-not-present = 无
bitstream-not-measured = 未测量
bitstream-loudness-checking = 正在查询…
bitstream-loudness-measuring = 正在测量…
bitstream-loudness-failed = 测量失败
bitstream-loudness-unavailable = 不可用
bitstream-below-gate = 低于门限
bitstream-silent = 静音

## 摘要行。

bitstream-codec = 编解码器
bitstream-content = 内容
bitstream-metadata = 元数据
bitstream-bit-rate-core = 码率 / 核心
bitstream-loudness-peak = 响度 / 峰值
    .hint = 整轨响度和真峰值，在响度归一化之前、按当前输出设置测量。
bitstream-apac-codec = 编解码器 / 采样率
bitstream-apac-layout = 声道布局
bitstream-apac-metadata = 元数据处理
bitstream-eac3-decoder = 解码器
bitstream-eac3-layout = 编码布局
bitstream-eac3-playback = 播放
# P = presentation，SS = 音频子流，与详情窗口一致。
bitstream-counts = { $presentations } P · { $substreams } SS · { $issues } 个问题

## 详情窗口标题区。

bitstream-issues-none = ✓ 0 个问题
bitstream-issues = ! { $count } 个问题
bitstream-reveal-file = 在文件夹中显示
bitstream-copy-report = 复制报告
bitstream-copied = 已复制到剪贴板
bitstream-tile-bit-rate = 码率 / 核心
bitstream-tile-content = 内容 / 配置
bitstream-tile-loudness = 响度 / 峰值
bitstream-tile-health = 流状态
bitstream-no-peak = 无峰值元数据
bitstream-true-peak = 真峰值 { $peak }
bitstream-frames = { $count } 帧
bitstream-channel-array = 声道阵列

## 详情表工具栏。

bitstream-filter-hint = 筛选字段（例如 peak、DRC、CRC）…
bitstream-collapse-all = 全部折叠
bitstream-expand-all = 全部展开
bitstream-field-count = { $count } 个字段
bitstream-hide-absent = 隐藏缺失项
bitstream-clear = 清除
bitstream-no-match = 没有匹配的位流字段。
bitstream-column-field = 字段
bitstream-column-value = 值
bitstream-copy-value = 复制
