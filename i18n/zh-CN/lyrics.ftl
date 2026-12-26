## 歌词：场景标题栏菜单、歌词检查器、舞台右键菜单、提示和拖放提示
## （src/lyrics/style.rs、src/app/lyric_ui*）。字体名（Fusion Pixel、Noto Sans）不翻译。

lyrics-title = 歌词
lyrics-off = 关

## 显示模式。

lyrics-mode-off = 关闭
    .hint = 只显示对象场景
lyrics-mode-subtitles = 字幕
    .hint = 在场景下方显示字幕，或在前墙显示专辑
# 没有歌词、只有专辑封面时的“字幕”模式。
lyrics-mode-front = 前墙
lyrics-mode-screen = 屏幕
    .hint = 紧凑的两行显示
lyrics-mode-wall = 墙面
    .hint = 在 3D 场景中完整显示
lyrics-mode-page = 整页
    .hint = 不显示 3D 场景的整页显示
# 场景标题栏按钮显示当前模式。
lyrics-menu-wall = 歌词墙
lyrics-menu-album = 专辑
lyrics-quick-controls = 歌词快捷设置
lyrics-full-panel = 完整面板 →

## 显示与表面。

lyrics-album-display = 专辑显示
lyrics-mount = 安装
lyrics-mount-in-wall = 嵌入前墙
lyrics-mount-floating = 悬浮
lyrics-album-cover = 专辑封面
lyrics-cover-on-wall = 封面上墙
lyrics-cover-on-screen = 封面上屏
lyrics-surface = 表面
lyrics-surface-slate = 暖石板
lyrics-surface-white = 暖白
lyrics-niche-depth = 壁龛深度
lyrics-slab-thickness = 屏板厚度
lyrics-depth-hint = 占房间深度的百分比
lyrics-hide-objects = 隐藏对象
    .hint = 隐藏立方体、轨迹、标签和 LFE 音箱。音频和电平表照常运行。
lyrics-fade-over-album = 专辑前方的对象淡出
lyrics-fade-over-lyrics = 歌词前方的对象淡出

## 字体与动效。

lyrics-typography = 字体与动效
lyrics-typeface = 字体
lyrics-font-pixel = 像素
lyrics-font-sans = 无衬线
lyrics-translation = 翻译
lyrics-translation-all = 全部
lyrics-translation-current = 当前行
lyrics-translation-only = 仅翻译
lyrics-highlight-words = 高亮逐字时间
lyrics-word-lift = 字跳动
lyrics-lift-single = 单字
lyrics-lift-wave = 波浪
lyrics-lift-height = 高度（点）
lyrics-pixel-arrow = 像素箭头
lyrics-dim-distant = 淡化远处的行
lyrics-pixel-scroll = 像素步进滚动
lyrics-line-transition = 换行效果
lyrics-effect-cut = 直切
lyrics-effect-typewriter = 打字机
lyrics-effect-scan-line = 扫描线
lyrics-effect-glitch = 故障
lyrics-effect-dissolve = 溶解
lyrics-effect-slide = 滑动
lyrics-translation-delay = 翻译延迟
lyrics-view-transition = 视图过渡

## 歌词检查器。

lyrics-inspector = 歌词检查器
lyrics-close-panel = 关闭歌词面板
lyrics-reset = 重置
    .hint = 重置显示、动效和本曲偏移，保留已关联的文件。
lyrics-reset-done = 歌词设置已重置
lyrics-quick-presets = 快速预设
lyrics-preset-minimal = 简洁字幕
lyrics-preset-slate = 石板壁龛
lyrics-preset-immersive = 沉浸整页
lyrics-preset-applied = 已应用“{ $preset }”
lyrics-display-surface = 显示与表面
lyrics-source-sync = 来源与同步

## 来源。

lyrics-loading = 正在加载…
lyrics-open-track = 打开一首曲目后才能关联歌词
lyrics-plain-text = 纯文本 · { $lines }
lyrics-word-timing = 逐字时间 · { $lines }
lyrics-line-timing = 逐行时间 · { $lines }
lyrics-album-only = 仅专辑
lyrics-none-found = 未找到歌词
lyrics-none-hint = 这首曲目没有歌词，可关联文件或把文件拖到这里
lyrics-origin-failed = 关联失败 · 已回退 · { $name }
lyrics-origin-linked = 已关联 · { $name }
lyrics-origin-file = 文件 · { $name }
lyrics-origin-embedded = 内嵌 · { $name }
lyrics-origin-track = 曲目 · { $name }
lyrics-link-unavailable = 已关联的歌词不可用，正在使用自动查找。拖入替换文件或取消关联。
lyrics-link = 关联歌词…
lyrics-unlink = 取消关联
lyrics-reload = 重新加载
lyrics-reveal = 显示位置
    .hint = 在文件夹中显示当前来源
lyrics-drop-here = 把 .lrc、.lrcx 或 .txt 拖到这里或舞台上
lyrics-folder = 歌词文件夹…
lyrics-clear = 清除

## 同步。偏移值已带符号（+200、−100）。

lyrics-offset = 偏移
    .hint = 正值让歌词提前显示。重置会保留文件自带的偏移。
lyrics-offset-detail = 文件 { $file } · 实际 { $effective } ms
lyrics-offset-drag-hint = 拖动或输入精确的毫秒偏移
lyrics-offset-reset-hint = 重置本曲偏移
lyrics-next-aligned = 已对齐下一行 · { $offset } ms
lyrics-line = 行
lyrics-previous-line = ↑ 上一行
lyrics-next-line = 下一行 ↓
lyrics-now = 当前
lyrics-next = 下一行
lyrics-align = 把下一行对齐到此刻
    .hint = 听到下一行开始时点击

## 舞台上。

lyrics-go-to-line = 转到第 { $line } 行
lyrics-seek-to = 跳转到 { $time }
lyrics-seek-unavailable = { $time } · 无法跳转
lyrics-back = 回到当前行
    .hint = 正在浏览歌词 · 4 秒后重新跟随播放
lyrics-use-white = 改用暖白
lyrics-use-slate = 改用暖石板
lyrics-mount-in-front = 嵌入前墙
lyrics-float = 悬浮显示
lyrics-show-objects = 显示对象
lyrics-delay = 歌词延后   −100 ms
lyrics-advance = 歌词提前   +100 ms
lyrics-offset-now = 歌词偏移 { $offset } ms
lyrics-copy-line = 复制当前行
lyrics-line-copied = 已复制当前行
lyrics-enlarge-cover = 放大封面
lyrics-open-inspector = 歌词检查器

## 拖放关联。

lyrics-link-fallback = 无法关联 · 正在使用自动查找
lyrics-linked = 歌词已关联到当前曲目
lyrics-drop-one = 一次只能拖入一个歌词文件
lyrics-loading-linked = 正在加载已关联的歌词…
lyrics-drop-needs-track = 先打开一首曲目，再把歌词拖到舞台或来源卡片上
lyrics-drop-media = 拖入 AC-4 / APAC / E-AC-3 媒体文件
lyrics-drop-single = 拖入单个歌词文件以关联
lyrics-drop-link = 把歌词关联到当前曲目
lyrics-drop-on-stage = 把歌词拖到舞台或来源卡片上

lyrics-tab-display = 外观
lyrics-tab-type = 排版
lyrics-tab-source = 来源
lyrics-source-kind = 识别结果
lyrics-source-title = 曲目
lyrics-source-file = 来源文件
lyrics-source-actions = 文件操作
lyrics-source-folder = 搜索目录
lyrics-align-short = 对齐下句
lyrics-effective-short = 总计 { $offset } ms
