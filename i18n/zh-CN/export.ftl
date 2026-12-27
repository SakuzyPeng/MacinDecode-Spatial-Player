## “导出视频”窗口（src/app/export_window.rs 及其检查器和时间轴）。写进导出文件的内容保持英文：
## 默认标题、文件名，以及画进画面的文字。编解码器、色彩和容器名称（HEVC、ProRes、Dolby Vision、
## HLG、Rec.709、AAC、ALAC、FLAC、MSAA、x265、ffmpeg）是名称，Az / El 是场景使用的角度缩写。
## 编码器和工作线程的错误保持原样。

export-window-title = 导出视频 — { $title }
export-video = 导出视频

## 预览。

export-composition = 构图预览
export-headroom-full = 余量 { $headroom }× · 1:1
export-headroom-compressed = 余量 { $headroom }× · 已压缩，需要 { $needed }×
export-hdr-requesting = 正在请求 HDR 显示…
export-sdr-preview = SDR 预览 · HDR 电平不可用
export-lyrics-page = 歌词整页
export-orbit-hint = 拖动环绕 · 滚动缩放
export-reading-duration = 正在读取音源时长…
export-duration-unavailable = 音源时长不可用
export-preparing-preview = 正在准备预览…
export-pan-start = 平移 · 起点
export-pan-end = 平移 · 终点
export-cancel = 取消
export-discard-angle = 放弃这个角度（Esc）
export-use-angle = 使用这个角度

## 页脚。

export-choose = 选择…
export-show-in-explorer = 在资源管理器中显示
export-reveal-in-finder = 在访达中显示
export-video-filter = 视频
export-replace = 替换视频？
    .action = 替换
export-estimate = { $frames } 帧 · { $duration } · 约 { $size } MB
export-plus-original = + 原始音频
export-binaural-only = 仅双耳
export-preparing = 正在准备导出…
export-stop = 停止
export-progress = { $stage } · { $frames } / { $total } 帧
export-speed = { $speed }× 实时   ·   剩余 { $remaining } 秒
export-complete = 导出完成
export-confirm-angle = 导出前请确认或取消这个角度。
export-unsupported-msaa = 不支持这个 MSAA。请在“输出 → 高级编码器”中更改。
export-original-needs-full = 原始音频需要完整的音源轨道。
export-preset-applied = 已应用“{ $preset }”
export-mov-lossless = MOV 无损轨道 · ALAC 24 位

## 编码线程报告的导出阶段。编码器自己的名称原样显示。

export-stage-measuring-both = 正在测量 Dolby Vision 和立体声响度
export-stage-measuring-dv = 正在测量 Dolby Vision
export-stage-measuring-loudness = 正在测量立体声响度
export-stage-encoder = 正在准备编码器
export-stage-clip-history = 正在准备片段历史
export-stage-finalizing = 正在收尾
export-stage-muxing = 正在合入原始音频
export-stage-complete = 完成

## HDR 电平。

export-capped = { $value } → 已封顶
    .hint = 峰值限制了这个电平。提高峰值后会恢复保存的值。
export-lyric-white = 歌词白
export-credits-white = 曲目信息白
export-cover-white = 封面白
export-lyric-highlight = 歌词高亮
export-stage-paper = 舞台纸白
export-meter-panel = 电平面板
export-link = 联动
    .hint = 跟随舞台纸白。
export-objects-peak = 对象峰值
export-trails-peak = 轨迹峰值
export-meter-tips = 电平条顶端
export-rolloff = 高光滚降
export-rolloff-hue = 纯色相
    .note = 最强的原色达到峰值时保持色相。
export-rolloff-luminance = 真实尼特（暖光）
    .note = 超过峰值时加入白色以匹配亮度。

## 检查器的标签页和“场景”页。

export-tab-scene = 场景
export-tab-color = 色彩与 HDR
export-tab-output = 输出
export-camera = 摄像机与运动
export-ortho = 正交
export-persp = 透视
export-sync-camera = 与播放器同步
export-view-iso = 等轴
export-view-back = 后视
export-view-side = 侧视
export-view-top = 顶视
export-view-listener = 听者
export-listener-note = 双耳音轨里的听者随这个镜头转头。
export-motion-static = 静止
export-motion-sway = 摇摆
export-motion-orbit = 360° 环绕
export-motion-pan = 两点平移
export-drag-view = 拖动预览来设置视角。
export-sway-yaw = 偏航 ±°
export-sway-pitch = 俯仰 ±°
export-period = 周期（秒）
export-curve = 曲线
export-curve-sine = 正弦
export-curve-ease = 缓动²
export-curve-linear = 线性
export-pitch-wave = 俯仰起伏 °
export-clockwise = 顺时针
export-edit-start = 编辑起点
export-edit-end = 编辑终点
export-view = 查看
export-swap = 交换起点和终点
export-overlays = 舞台叠加
export-objects-hidden = 歌词显示中已开启“隐藏对象”。
export-object-ids = 对象 ID
    .hint = 在立方体表面显示声道名称或对象编号。
export-include-level = 包含电平
export-trails = 轨迹
    .hint = 轨迹和地面标记
export-meters = 电平表
export-bottom = 底部
export-right = 右侧
export-fast = 快速
export-hud = 标题和时间码
export-room = 实体房间
export-plan = 周围平面图
export-loading-lyrics = 正在加载歌词和封面…
export-lyrics-cover = 歌词与封面
export-cover-badge = 左上角显示封面
export-timing-offset = 导出时间偏移
export-static-line = 静态行

## 色彩与 HDR。

export-color-pipeline = 色彩管线
export-sdr-note = Rec.709 标准动态范围。切换到 HDR 后可调整纸白和高光电平。
export-peak = 峰值
export-paper = 纸白
    .hint = 同时设置舞台和电平面板的白色，单位为尼特。
export-element-levels = HDR 元素电平
export-reset-levels = 重置电平

## 输出。

export-presets = 快速导出预设
export-preset-web = 网页 1080p60 SDR
export-preset-dolby = 4K60 Dolby Vision
export-preset-vertical = 竖屏 9:16
export-preset-master = ProRes 422 母版
export-video-format = 视频格式
export-resolution = 分辨率
export-frame-rate = 帧率
export-quality = 质量
export-quality-standard = 标准
export-quality-high = 高
export-quality-archival = 存档
export-audio-track = 音轨
export-audio-binaural = 双耳
export-audio-original = 原始
export-audio-dual = 双轨
export-audio-video-only = 仅视频
export-demo-no-original = 演示没有原始音频流。
export-original-needs-full-range = “原始”和“双轨”需要“完整”范围，才能跨帧边界保留空间音频。
export-original-copied = 原始音频按原样复制。下方的控件只影响双耳音轨。
export-original-only = 复制原始音频，不重新编码、不归一化、不做耳机处理。
export-renderer = 渲染器
export-codec = 编解码器
export-include-hptf = 包含耳机 HpTF
export-normalize = 把片段归一化到 −14 LUFS
export-track-1 = 音轨 1
export-track-2 = 音轨 2
export-default-track = 默认
export-alternate-group = 双轨互斥组
export-encoder-auto = 自动
export-advanced = 高级编码器   ·   { $samples }× MSAA · { $encoder }
export-hardware-first = 自动 · 优先硬件
export-external-x265 = 外部 x265
export-browse = 浏览…

## 时间轴。

export-set-in = 设为入点
export-set-out = 设为出点
export-set-hint = 用当前位置作为裁剪点
export-previous-frame = 上一帧
export-next-frame = 下一帧
export-play = 播放
export-pause = 暂停
export-play-hint = 播放或暂停预览（空格）
export-reset = 重置
export-reset-hint = 回到范围起点
export-clip = 片段
export-full = 完整
export-duration = 时长 { $duration }
export-reset-clip = 重置片段
export-in = 入点
export-out = 出点
export-position-hint = { $seconds } 秒 · 拖动，或输入秒数或 mm:ss

export-settings = 导出设置
export-file = 输出文件
export-projection = 投影方式
export-view-presets = 预设视角
export-meter-position = 电平表位置
export-meter-unit = 电平单位
