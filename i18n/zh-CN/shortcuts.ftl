## 设置 → 快捷键（src/app/shortcuts_page.rs），以及提示里带的按键（src/shortcuts.rs）。

shortcuts-nav = 快捷键
shortcuts-usual = 默认
shortcuts-changed = 已改 { $count } 项

## 页面：每个动作和它的按键，以及正在改的按键显示什么。

shortcuts-all = 全部快捷键
shortcuts-all-note = 点一个按键，再按下新的
shortcuts-reset-all = 全部重置
shortcuts-none = 未设置
shortcuts-press = 按下新按键
shortcuts-recording = Esc 取消，{ $clear }清除
shortcuts-reserved = { $key } 留给列表、对话框和窗口
shortcuts-fine = Shift 留给转头的微调
shortcuts-taken = { $key } 已用于「{ $action }」
shortcuts-taken-pair = { $key } → { $base } · 加 Shift → { $shifted }
shortcuts-take = 改用到这里
shortcuts-listener-hint = 软件双耳和 Windows 对象直通时有效。系统空间音频的朝向由系统决定。
shortcuts-pages-hint = 带 { $command } 的组合和功能键（F1、F2 等）在输入文字时也有效。

## 动作。

shortcut-play-pause = 播放或暂停
shortcut-play-pause-note = 没有打开曲目时，播放选中的一首
shortcut-backward = 后退 5 秒
shortcut-backward-note = 连按可以累加
shortcut-forward = 前进 5 秒
shortcut-forward-note = 连按可以累加，最多到曲末
shortcut-previous = 上一首
shortcut-previous-note = 随机播放时回到刚才那首
shortcut-next = 下一首
shortcut-next-note = 随机播放时随机选一首
shortcut-volume-down = 音量调小
shortcut-volume-up = 音量调大
shortcut-volume-note = 每次 5%，按住连续调
shortcut-mute = 静音
shortcut-mute-note = 再按一次恢复原来的音量
shortcut-next-view = 切换视角
shortcut-next-view-note = 在舞台上依次换到下一个预设
shortcut-turn-left = 向左转头
shortcut-turn-right = 向右转头
shortcut-turn-note = 每次 5°，按住 Shift 为 1°
shortcut-look-up = 抬头
shortcut-look-down = 低头
shortcut-look-note = 步长相同，最多到 85°
shortcut-recenter = 回中
shortcut-recenter-note = 面向正前方，也重设传感器的参考
shortcut-hold = 保持朝向
shortcut-hold-note = 暂停跟随，再按一次恢复
# { $page } 是页面在左侧导航栏里的名字。
shortcut-go-to = 转到{ $page }
shortcut-albums-note = 曲库里的全部专辑
shortcut-songs-note = 曲库里的全部歌曲
shortcut-artists-note = 曲库里的全部艺人
shortcut-playlists-note = 上次查看的那张列表
shortcut-search-note = 直接输入要找的内容
shortcut-favourites-note = 收藏的歌曲、专辑和艺人
shortcut-stage-note = 再按一次回到原来的页面
shortcut-settings-note = 上次查看的那个分区

## 不能修改的按键。

shortcuts-fixed = 固定按键
shortcuts-fixed-lists = 列表中的固定按键
shortcuts-fixed-window = 窗口的固定按键
shortcut-select-all = 全选
shortcut-play-selected = 在播放列表里播放所选
shortcut-remove-selected = 移除所选
shortcut-dismiss = 取消选择或关闭
shortcut-zoom = 放大或缩小界面
shortcut-quit = 退出

## 键名，以及带按键的提示。

shortcut-key-space = 空格
shortcut-key-backspace = 退格
shortcut-key-backspace-mac = 退格
shortcut-hint = { $text }（{ $key }）
