# 解码契约

## 数据路径

播放器不调用系统媒体解码器，解码在所有平台上相同。文件名里的 Windows 是历史原因，契约本身与平台无关。AC-4 压缩数据只经过锁定
提交的 `MacinDecode-AC4-Core`；APAC 走 `MacinDecode-APAC-Core`（`decoder::apac`），见
[ARCHITECTURE.md](ARCHITECTURE.md#apac-适配)；E-AC-3 走实验性第三方解码器 OpenJOC（`decoder::eac3`），见
[ARCHITECTURE.md](ARCHITECTURE.md#e-ac-3-适配openjoc)。三者共用下面的 FIFO 和 `PlaybackKey`，seek 各有自己的
安全点规则：

```text
MP4/M4A ── macindecode-ac4-mp4 ── bounded raw_ac4_frame ─┐
raw AC-4 ─ macindecode-ac4-bitstream SyncFrameIter ──────┤
                                                          v
                         Ac4DecoderSession (Full A-JOC objects, or a native channel bed)
                                                          │
                         normalized mono planar f32 + OAMD state/ramps
                                                          v
                                    2-second owned Scene FIFO
                                                          ^
APAC (CAF / MP4) ── apac-container Playback ──────────────┤
E-AC-3 (MP4 / raw) ─ OpenJOC (objects / channels / I0) ───┘
```

MP4 edit list、priming、composition time 与 presentation shift 在把 AU 交给 Scene Session 前用
Core 的整数时间线 API 换算。裸流按 TOC 的 codec frame length 推进整数采样时间。

活动文件由当前 request 持有的文件句柄按需读取：MP4 元数据（上限 64 MiB）共享一份，压缩包按描述符逐个读取，
顺序读取使用 256 KiB 缓冲，不再把整个文件读进内存。初始顺序解码在完成容器/首帧探测后立即开始；
独立的 `ac4-seek-index` worker 同时扫描 AU、绝对 presentation 时间和安全随机访问点，因此首次预缓冲
不等待完整索引。索引完成前 UI 会显示 indexing 状态并禁用 seek，播放本身不受影响。

## FIFO 所有权

`Ac4DecoderSession::decode_access_unit` 返回的视图只在 Session 下一次可变调用前有效。播放器在
worker 内立即复制以下最小语义，然后才允许 Session 继续：

- 配置代次、presentation 下标/ID、采样率、整数起点与长度；
- 稳定 Scene element ID；
- 每个对象一路 normalized mono `f32` PCM；
- 原生 LFE PCM：AC-4 最多一路；Scene 类型最多容纳两路独立 LFE，供 APAC 22.2 使用；
- 帧起点的 active、Cartesian position、linear gain 与 semantic-complete 状态；
- 帧内 metadata update 的 offset、ramp、changed mask 与完整目标状态。

FIFO 按每声道时间帧计量，容量为当前采样率的 2 秒。它保存的是 Scene block，而不是把对象交错
成传统 channel bed，因此后端仍可按准确的 element ID 和 ramp 时间提交动态空间对象。

## 并发与来源切换

每次打开或关闭来源都会递增 request ID；同一文件内的 seek、结束后重播、设备恢复和拓扑恢复只递增
playback epoch。两者组成 `PlaybackKey`，FIFO、decode event 和 Scene reader 都拒绝旧 key。worker 在
AU 之间以及 FIFO 满载等待时检查控制命令，因此快速连续 seek 或切换播放列表时，旧 PCM 不会进入
当前空间流。

## Seek 契约

- MP4/M4A 索引同时要求 sample table 标记同步样本，且 Core topology 报告
  `RandomAccess::Full`；两者缺一不可。
- 裸 `.ac4` 使用 sync-frame 字节范围和 Core 的 `RandomAccess::Full`。索引同时验证整条流采样率
  不变并计算总时长。
- seek 从目标之前最近的安全 AU 完整重置 Session，解码到目标所在 Scene block；render
  source 以绝对 playhead 在 block 内裁到目标采样。PCM、OAMD 初始状态和 ramp 都按该采样位置对齐。
- 若最近候选在产出目标 PCM 前仍被 Core 音频层拒绝，会在同一 epoch 内退到前一个 Full 候选重试；
  一旦已经产出目标 PCM，后续真实码流错误不会被回退逻辑掩盖。
- 目标之前没有安全点时拒绝 seek，队列和当前 renderer 保持不变。seek 到精确文件结尾会直接进入 EOS。
- 播放结束后重播会执行 `seek(0)`，不关闭文件、不重新读盘。

## 当前限制

- `audio-decode` 由 Cargo feature `decode`（默认开）控制，与平台无关；
  `--no-default-features` 关掉它得到只做 inspection 的外壳。**没有回放后端的平台仍然能解码。**
- presentation 使用 `AutoUnique`；多 presentation 文件会得到 Core 的结构化选择错误，尚无 UI 选择器。
- AC-4 支持 Full A-JOC 对象、Core 支持的立体声／5.1／5.1.4 原生声道床（`decoder::ac4_bed`，每个声道带
  源扬声器标签，作为固定位置元素进入 Scene），以及 IMS 的兼容双声道。Core 明确拒绝的 direct-object 或未实现
  工具不会静默回退。
- 压缩数据按需读取，内存只保留元数据和当前包；PCM 始终受 2 秒 FIFO 限制。
- 每次实际读盘前后检查文件长度和修改时间；检测到就地改写会停止播放并报错，需要把文件移除后重新添加。
  改名、路径替换或删除不影响已打开的句柄。
- 裸流中途改变采样率会安全报错，不跨采样率拼接时间线。

原生对象提交与坐标契约见 [WINDOWS_SPATIAL_AUDIO.md](WINDOWS_SPATIAL_AUDIO.md)。
