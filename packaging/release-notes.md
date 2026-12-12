## 简体中文

**MacinDecode AC-4 Player 已更名为 MacinDecode Spatial Player。** v0.2.0 预览版新增 APAC 多声道播放和实验性 E-AC-3 / JOC 解码。戴上耳机就能试听内置参考监听室，也可以把三维场景和双耳音轨一起导出为视频。

### 下载与升级

在下方 **Assets** 中选择一个安装包。安装只针对当前用户，无需管理员权限。

| 平台 | 安装包 |
| --- | --- |
| Windows 11，Intel / AMD 64 位 | `MacinDecode-Spatial-Player-0.2.0-x86_64-pc-windows-msvc.msi` |
| macOS 14 或更新版本，Apple 芯片 Mac | `MacinDecode-Spatial-Player-0.2.0-aarch64-apple-darwin.pkg` |

**从 v0.1.2 或更早版本升级时，请先退出旧版。** 首次使用默认数据目录启动时，如果新版目录尚不存在，播放器会复制旧版的播放列表、续播位置、设置、SOFA、耳机补偿配置和皮肤。旧目录会保留作备份。

- **Windows** 直接运行 MSI 即可替换旧版。
- **macOS** 请从 `~/Applications` 启动新版。旧应用会保留，系统可能重新询问蓝牙和运动传感器权限。

两个预览版安装包均未正式签名，系统可能提示无法验证开发者。随附的 `.sha256` 和 `.json` 分别用于校验安装包和查看构建信息。

### 本次更新

- **AC-4** 新增立体声、5.1 和 5.1.4 原生声道床及 IMS 兼容双声道播放。**APAC** 支持从单声道到 22.2 的离散布局和按帧跳转。场景与电平表显示源声道名称。
- **E-AC-3 / JOC 实验性播放**使用第三方解码器 OpenJOC，支持普通声道和符合条件的 48 kHz JOC 对象。若首个访问单元无法绑定 JOC 对象，整轨使用 I0 兼容声道。可在 **Details…** 查看实际模式、回退原因及放宽对象绑定检查的提示。
- **系统空间音频**按离散源布局输出，对象节目可选 SAF VBAP 或 Triple Balance。**软件双耳**新增 Room 渲染器，内置 48 kHz 参考监听室，支持导入房间包、调节早反射与后期混响，并自动适配房间采样率。耳机补偿可为左右耳分别选择配置。
- **头部追踪**支持 PoseBridge 蓝牙和 USB 设备、安装方向检查与磁力计校准。软件双耳和 Windows 对象直通均可在场景右上方点击 **Recenter** 回正，按 `H` 暂停或恢复跟随。
- **音量均衡**默认关闭。选择 **Wait** 可等整曲测量完成后播放，选择 **Fast** 可立即播放并在结果就绪后平滑调整。目标为 −18 LUFS，测量结果按曲目和输出配置保存。可在 **Manage playlists → Measure loudness** 批量测量。
- 点击 **Export Video…** 可选择片段、运镜和叠层，导出 MP4 · HEVC Main 10（Rec.709 SDR）。可选 AAC、ALAC、FLAC 双耳音轨或仅导出画面。请保持导出窗口打开，关闭窗口会取消任务。

### 使用提示

没有素材时可先点 **Demo**。Windows 对象直通需要在系统中启用空间声音，普通耳机可直接选择 **Software binaural**。APAC HOA 暂不支持。视频导出需要可用的 HEVC Main 10 硬件编码器，或带 10-bit `libx265` 的外部 FFmpeg。Dolby Vision 和 ProRes 尚未开放。

[中文上手说明](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.2.0/README.md) · [用户手册](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.2.0/docs/MANUAL.md) · [相对 v0.1.2 的完整变更](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/compare/v0.1.2...v0.2.0) · [反馈问题](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/issues)

---

## English

**MacinDecode AC-4 Player is now MacinDecode Spatial Player.** The v0.2.0 preview adds multichannel APAC playback and experimental E-AC-3 / JOC decoding. You can listen in a virtual reference room over headphones and export the 3D scene as a video with a binaural soundtrack.

### Download and upgrade

Choose one installer under **Assets** below. Both install for the current user without administrator privileges.

| Platform | Installer |
| --- | --- |
| Windows 11 on 64-bit Intel or AMD | `MacinDecode-Spatial-Player-0.2.0-x86_64-pc-windows-msvc.msi` |
| macOS 14 or later on Apple silicon | `MacinDecode-Spatial-Player-0.2.0-aarch64-apple-darwin.pkg` |

**Quit the old player before upgrading from v0.1.2 or earlier.** On first launch with default storage, if the new data folder does not yet exist, the player copies your playlists, playback position, settings, SOFA files, headphone profiles and skins. It keeps the old folder as a backup.

- **Windows** users can run the MSI to replace the old player.
- **macOS** users should open the new app in `~/Applications`. The old app stays in place. macOS may ask for Bluetooth and motion permissions again.

Both preview installers are unsigned. Your system may warn that it cannot verify the developer. The accompanying `.sha256` files let you verify the downloads, and the `.json` files contain build details.

### What’s new

- **Playback and inspection** now cover native AC-4 stereo, 5.1 and 5.1.4 beds and the IMS compatible stereo mix. APAC supports discrete layouts from mono to 22.2 with frame-exact seeking. The scene and meters show source channel names.
- **Experimental E-AC-3 / JOC playback** uses the third-party OpenJOC decoder for channel audio and supported 48 kHz JOC objects. If the first access unit cannot bind objects, the whole track plays the I0 compatibility channels. **Details…** shows the active mode, any fallback reason and notices about relaxed object binding.
- **Speakers and headphones** gain new rendering options. System spatial audio follows discrete source layouts and offers SAF VBAP or Triple Balance for objects. The new **Room** binaural renderer includes a 48 kHz reference room. Import room packages, adjust early reflections and late reverb, and let the player resample to the room’s native rate. Headphone compensation now supports separate profiles for each ear.
- **Head tracking** supports PoseBridge over Bluetooth and USB, with mounting checks and magnetometer calibration. In software binaural and Windows object passthrough modes, click **Recenter** above the scene to reset your listening direction. Press `H` to hold or resume tracking.
- **Volume leveling** is off by default. Choose **Wait** to measure the track before playback or **Fast** to start immediately and fade in the gain when ready. The player targets −18 LUFS and saves measurements per track and output configuration. Use **Manage playlists → Measure loudness** to measure a playlist in advance.
- **Video export** lets you choose a clip, camera motion and overlays under **Export Video…**. Export MP4 · HEVC Main 10 in Rec.709 SDR with binaural AAC, ALAC or FLAC audio, or choose video only. Keep the export window open until it finishes. Closing it cancels the job.

### Before you start

Try **Demo** if you have no files handy. Windows object passthrough requires spatial sound to be enabled in Windows. **Software binaural** works with ordinary headphones. APAC HOA playback remains unsupported. Video export requires an available HEVC Main 10 hardware encoder or an external FFmpeg with 10-bit `libx265`. Dolby Vision and ProRes are not yet available.

[English quickstart](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.2.0/README.en.md) · [User manual](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.2.0/docs/MANUAL.en.md) · [Full changelog since v0.1.2](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/compare/v0.1.2...v0.2.0) · [Report an issue](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/issues)
