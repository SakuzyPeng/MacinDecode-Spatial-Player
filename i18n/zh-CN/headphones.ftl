## 设置窗口的耳机补偿（HpTF）页（src/app.rs）。AutoEq、ParametricEQ 和滤波器类型名
## （Peaking、LowShelf……）是名称。数字已格式化，页面需要符号时带符号。保存出的配置文件
## 的文件名和注释写入磁盘，保持英文。

hptf-shared = 共用配置
hptf-separate = 左右分开
hptf-ear-left = 左
hptf-ear-right = 右
hptf-none = 无
hptf-ear-profile = { $ear }：{ $profile }
hptf-profile = 配置文件：{ $profile }
hptf-choose-left = 从下方列表中为左耳选择配置文件。
hptf-choose-right = 从下方列表中为右耳选择配置文件。
hptf-provenance = AutoEq ParametricEQ 配置文件，按原样应用到耳机信号。它以哪条目标曲线为准由生成者决定，文件里没有记录；请与你的 SOFA 所均衡到的参考声场配对使用。
hptf-choose = 选择 AutoEq 配置文件…
hptf-refresh = 刷新配置文件夹
hptf-folder = 文件夹
hptf-search = 搜索 AutoEq 配置文件…

## 调整旋钮。

hptf-auto-trim = 曲线仍高于 0 dB 时进一步衰减
    .hint = 关闭时原样使用配置文件自己的 Preamp 行。这里限制的是频率响应，不是瞬态峰值。
hptf-bass = 低频
    .hint = 105 Hz、Q 0.70 的低架滤波器，与 AutoEq 自带的 --bass-boost 形状相同，所以在没有低频提升的配置上加 +6 dB 得到的正是官方预设，而不是近似。
hptf-tilt = 倾斜
hptf-tilt-hint = 以约 { $pivot } Hz 为转折的直线斜率，在 20 Hz–20 kHz 内与直线相差不超过四分之一分贝。扩散场目标与 Harman 目标大约相差 -1 dB/oct。
hptf-reset = 重置
hptf-save = 另存为配置文件…
    .hint = 将调整后的配置文件保存到 hptf/ 并选中，低频和倾斜归零。左右耳使用同一文件时只保存一份，使用不同文件时各保存一份。

## 响应。

hptf-response = 配置文件响应
hptf-no-response = 没有配置文件响应
hptf-dashed = 虚线：仅配置文件
    .hint = 虚线不含低频和倾斜调整。
hptf-ear-line = { $ear } · { $profile }
hptf-full-comparison = 完整对比：{ $low } 到 { $high } dB
hptf-versus = 对比
hptf-as-written = { $profile } · 原样
# 某只耳朵的说明，或某个配置文件的错误，带上名字。
hptf-named = { $name }：{ $text }
hptf-cannot-read = 无法读取此配置文件：{ $error }
hptf-status-both = 选择左右两只耳朵的配置文件后才能应用耳机补偿。
hptf-status-bypassed = 补偿已旁通。
hptf-status-preview = 预览 · 估算的自动衰减。
hptf-status-selected-trim = 已选择 · 自动衰减前的响应。
hptf-status-selected = 已选择，尚未运行。
hptf-status-choose = 从列表中选择一个 AutoEq 配置文件。

## 渲染器的报告。

hptf-bands = { $count } 个频段
hptf-bands-adjusted = { $file } 个频段 + { $added } 个调整
hptf-in-use = 使用中 · { $bands } · 前级 { $preamp } dB
hptf-trimmed = 衰减 { $trim } dB
hptf-peaks = 峰值高出满刻度 { $peak } dB，输出上限会把它拉回。{ $text }
hptf-showing-bands = 显示 { $shown } 个频段，但渲染器正在运行 { $running } 个。
hptf-showing-preamp = 显示的前级为 { $shown } dB，但渲染器读到 { $read } dB。
hptf-showing-peak = 显示的峰值为 { $shown } dB，但渲染器测得 { $measured } dB。

## 同一文件的两次读取。

hptf-reading-preamp = 这里读到前级 { $ours } dB，但渲染器读到 { $renderer } dB。
hptf-reading-filters = 这里读到 { $ours } 个启用的滤波器，但渲染器读到 { $renderer } 个。
hptf-reading-kind = 这里把第 { $band } 个滤波器读作 { $ours }，但渲染器读作 { $renderer }。
hptf-reading-value = 这里把第 { $band } 个滤波器的{ $field }读作 { $ours }，但渲染器读作 { $renderer }。
hptf-field-fc = 频率（Fc）
hptf-field-gain = 增益
hptf-field-q = 品质因数（Q）
hptf-renderer-rejects = 渲染器不会读取此配置文件：{ $error }
hptf-ours-wrong = 渲染器能正常读取此配置文件，所以出错的是这边对它的读取。

hptf-comparison = 补偿对比（A/B）
hptf-apply = 应用补偿
hptf-strategy = 声道配置
hptf-filter-short = 筛选配置…
hptf-auto-label = 自动衰减
hptf-folder-label = 配置文件目录

hptf-preamp = 前级 { $db } dB
hptf-peak-alert = 峰值 { $db } dBFS

hptf-edit-left = 左耳
hptf-edit-right = 右耳
hptf-import-short = 导入…
hptf-refresh-short = 刷新
