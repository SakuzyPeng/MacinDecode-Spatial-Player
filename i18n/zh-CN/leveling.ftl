## 响度归一化，涵盖舞台和播放条的模式选择、“输出与模式”页上的表格（src/app/leveling.rs），以及
## “管理播放列表 → 测量响度”（src/playlist_ui/measurements.rs）。LUFS 和真峰值是单位名。
## 分析错误来自工作线程，保持原样。

leveling-title = 响度归一化
leveling-off = 关
leveling-wait = 等待
leveling-fast = 快速
leveling-target = 目标响度
leveling-headroom = 真峰值余量
leveling-boost = 最大提升 { $db } dB
leveling-measured = 测量结果
leveling-peak = 真峰值
leveling-gain = 增益 { $db } dB
leveling-off-note = 保持原始电平
leveling-wait-note = 播放前完成测量
leveling-fast-note = 先播放，再淡入测得的增益
leveling-description = “等待”在播放前完成测量。“快速”从原始电平开始，用一秒淡入测得的增益。增益生效后才启用峰值保护。两种方式都从第一帧起使用已保存的结果。
leveling-measurement = 测量方式
leveling-route-windows = 参考扬声器渲染
leveling-route-objects = 对象按 7.1.4 渲染
leveling-route-system = 扬声器信号
leveling-route-before = 系统空间化之前
leveling-route-binaural = 双耳
leveling-route-facing = 面朝前方
leveling-route-compensated = 面朝前方，应用当前 HpTF

## 状态行。

leveling-ready-next = 准备测量下一首曲目
leveling-measuring = 正在测量曲目响度…
leveling-measuring-percent = 正在测量曲目响度 · { $percent }%…
leveling-result = { $summary } · 增益 { $gain } dB
leveling-saved = 已保存的结果
leveling-not-saved = 未保存（{ $error }）
leveling-failed = 原始电平 · { $message }

## 按播放列表测量响度。

measure-loudness = 测量响度
measure-cancel = 取消
measure-start = 开始
measure-note = 使用各引擎当前的设置。已保存的测量会跳过。
measure-tracks-outputs = { $tracks } 首曲目 × { $outputs } 种输出
measure-progress = { $completed }/{ $total } · 已缓存 { $cached } · 失败 { $failed } · { $state }
measure-running = { $count } 个进行中
measure-cancelled = 已取消
measure-done = 完成
measure-first-errors = 前 20 个错误
measure-show-errors = 显示错误

leveling-reference = 参考规格
leveling-track = 当前曲目读数
leveling-applied-gain = 应用增益
leveling-limit = 上限 { $db } dBTP
