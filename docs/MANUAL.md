# 用户手册

**简体中文** · [English](MANUAL.en.md) · [返回 README](../README.md)

[README](../README.md) 负责让你装上、打开、放出第一声。这份手册接着往下讲：**窗口里每样东西读的是什么**。
它不是设计文档——[开发者文档](#延伸阅读)在另一边，讲的是代码怎么组织的；这里只讲你在屏幕上看得见的部分。

手册按主题分成十篇，不必从头读。想知道场景里那些方块和光圈在说什么，去[响度显示](manual/scene.md#响度显示lvl)；
想知道该选哪个播放模式、耳机补偿为什么只在一个模式下出现，去[播放模式](manual/playback.md)。

## 目录

### [窗口一览](manual/window.md)

导航栏、播放条、快捷键、队列、曲库各页、播放列表、舞台和设置页。

- [快捷键](manual/window.md#快捷键)
- [系统媒体控制](manual/window.md#系统媒体控制)
- [播放队列](manual/window.md#播放队列)
- [专辑、歌曲、艺人、搜索与收藏](manual/window.md#专辑歌曲艺人搜索与收藏)
- [播放列表](manual/window.md#播放列表)
- [舞台](manual/window.md#舞台)
- [设置](manual/window.md#设置)
- [界面语言](manual/window.md#界面语言)

### [三维场景](manual/scene.md)

方块、光圈、编号和电平表读的是什么，以及每个视觉开关。

- [听者视角](manual/scene.md#听者视角)
- [视觉设置](manual/scene.md#视觉设置)
  - [元素标签（ID）](manual/scene.md#元素标签id)
  - [响度显示（LVL）](manual/scene.md#响度显示lvl)
  - [持续静音对象淡出](manual/scene.md#持续静音对象淡出)
  - [电平表](manual/scene.md#电平表)
  - [听者皮肤](manual/scene.md#听者皮肤)
  - [房间视图](manual/scene.md#房间视图)

### [歌词与封面](manual/lyrics.md)

歌词和封面的显示方式、来源与校时。

- [歌词来源与校时](manual/lyrics.md#歌词来源与校时)
- [字体与动画](manual/lyrics.md#字体与动画)

### [播放模式](manual/playback.md)

声音走哪条路、该选哪个模式、HRTF、房间渲染器和响度归一化。

- [四种模式](manual/playback.md#四种模式)
- [设置页的分区](manual/playback.md#设置页的分区)
- [系统空间音频](manual/playback.md#系统空间音频)
- [扬声器渲染算法](manual/playback.md#扬声器渲染算法)
- [软件双耳与 HRTF](manual/playback.md#软件双耳与-hrtf)
- [响度归一化](manual/playback.md#响度归一化)

### [耳机补偿（HpTF）](manual/headphones.md)

载入 AutoEq 配置，按左右耳和低频调整。

- [载入一份配置](manual/headphones.md#载入一份配置)
- [左右耳分开](manual/headphones.md#左右耳分开)
- [逐段核对](manual/headphones.md#逐段核对)
- [低频与倾斜](manual/headphones.md#低频与倾斜)
- [存成新配置](manual/headphones.md#存成新配置)
- [和 SOFA 的参考场配套](manual/headphones.md#和-sofa-的参考场配套)

### [头部追踪与听者朝向](manual/head-tracking.md)

听者朝向从哪里来、怎样回中和保持，以及 OSC 输入。

- [OSC 头追](manual/head-tracking.md#osc-头追)

### [PoseBridge 传感器](manual/posebridge.md)

连接、安装检查、设备设置、增强追踪、诊断和磁校准。

- [传感器端增强](manual/posebridge.md#传感器端增强)
- [修改设备设置](manual/posebridge.md#修改设备设置)
- [准备增强数据](manual/posebridge.md#准备增强数据)
- [诊断](manual/posebridge.md#诊断)
- [校准、归零与保存](manual/posebridge.md#校准归零与保存)
- [磁校准](manual/posebridge.md#磁校准)

### [文件与格式](manual/formats.md)

APAC 和 E-AC-3 的支持范围、码流详情、诊断和文件限制。

- [APAC 多声道](manual/formats.md#apac-多声道)
- [E-AC-3（实验性第三方）](manual/formats.md#e-ac-3实验性第三方)
  - [对象绑定的诊断](manual/formats.md#对象绑定的诊断)
- [查看文件内部](manual/formats.md#查看文件内部)
  - [文件的限制](manual/formats.md#文件的限制)

### [导出对象视图](manual/export.md)

把三维场景和双耳音轨导出成视频。

- [歌词与封面导出](manual/export.md#歌词与封面导出)
- [预览与片段](manual/export.md#预览与片段)
- [摄像机与运动](manual/export.md#摄像机与运动)
- [舞台叠加](manual/export.md#舞台叠加)
- [音轨](manual/export.md#音轨)
- [视频格式、色彩与编码器](manual/export.md#视频格式色彩与编码器)
- [保存](manual/export.md#保存)

### [内置演示曲目](manual/demo.md)

自带的曲子是什么，依次演示什么。

- [曲子](manual/demo.md#曲子)
- [它依次演示什么](manual/demo.md#它依次演示什么)

## 延伸阅读

用户侧：[README](../README.md)（安装、平台支持、常见问题、从源码构建）。

开发者侧（中文设计文档，讲的是代码怎么组织的，不是怎么用）：
[架构](ARCHITECTURE.md) ·
[播放集成（MacinRender）](MACINRENDER.md) ·
[解码契约](WINDOWS_DECODE.md) ·
[Windows Spatial Audio](WINDOWS_SPATIAL_AUDIO.md) ·
[播放列表与持久化](PLAYLISTS.md) ·
[数据目录与托管文件夹](STORAGE.md) ·
[曲库与界面规范](LIBRARY_PLAN.md) ·
[界面翻译](I18N.md) ·
[传感器端增强](POSEBRIDGE-ENHANCEMENT.md) ·
[磁校准](POSEBRIDGE-MAGNETIC.md) ·
[安装包与 CI](PACKAGING.md)
