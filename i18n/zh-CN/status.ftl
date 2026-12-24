## 舞台信息表上方的消息，以及曲库自己的消息。正常播放时没有消息，读数在诊断里。
## 工作线程送来的错误原样显示，为英文。

status-add-or-drop = 添加或拖入 AC-4 / APAC / E-AC-3 媒体文件
status-replaying = 从头重新播放
status-seeking-to = 正在跳转到 { $time }
status-settings-unchanged = 音频设置未更改：{ $error }
status-restoring-output = 正在恢复先前的输出：{ $error }
status-endpoint-restored = 兼容的音频端点已恢复，继续播放
status-endpoint-restored-blocked = 兼容的端点已恢复，但暂时无法继续播放：{ $error }
status-adapting-topology = 正在让输出适应场景拓扑变化
status-switching-endpoint = 正在切换 Windows 音频端点
status-preparing-settings = 正在准备音频设置
status-reconfiguring = 正在从当前播放位置重新配置音频
status-applying-prepared = 正在应用已准备好的音频设置
status-demo-opening = 正在打开内置演示
status-opening = 正在打开 { $name }
status-media-changed = 媒体已变化，已准备从头播放
status-finished-item = 已播完的项目已准备从头播放
status-position-lost = 无法恢复保存的位置，已准备从头播放

## 解码器状态。

decoder-source = 音频源
decoder-worker-unavailable = Windows 解码工作线程不可用
decoder-opening = 正在打开 { $source }
decoder-buffering = 解码器已缓冲 { $buffered } / { $target } ms
decoder-failed = { $source } 解码失败：{ $error }。按播放从头重试。
decoder-unknown-error = 未知解码错误

## 正在播放的曲目为什么不能跳转。

seek-indexing = 正在建立定位索引，完成后才能跳转
seek-no-point = 当前曲目没有可用的安全跳转点
seek-unavailable = 无法跳转：{ $error }

## 音频输出状态。

output-opening = 正在打开 { $device }
output-buffering = 正在缓冲音频输出
output-failed = 空间音频输出失败：{ $error }
output-unknown-error = 未知原生输出错误

## 场景预览：没有声音的舞台。

preview-silent = 只有场景预览，没有音频输出
preview-failed = 场景预览失败：{ $error }
preview-unknown-error = 未知场景错误

## 曲库。

library-loading = 正在载入曲库…
library-ready = 曲库已就绪
library-recovered = 存储已恢复，请重试失败的播放列表操作
library-moved-waiting = { $count } 个被移走的文件等你在「设置 → 曲库文件夹」里决定
