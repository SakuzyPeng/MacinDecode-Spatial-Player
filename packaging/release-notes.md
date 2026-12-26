## 简体中文

MacinDecode Spatial Player **v0.3.0** 新增曲库、可编辑的播放队列和中英文界面。你可以在舞台上跟着逐字歌词看声音对象移动，也可以从听者视角导出视频，保留原始空间音轨。

### 下载与升级

退出旧版，在下方 **Assets** 中选择一个安装包。应用安装在当前用户目录，无需管理员权限。

| 平台 | 安装包 |
| --- | --- |
| Windows 11，Intel / AMD 64 位 | `MacinDecode-Spatial-Player-0.3.0-x86_64-pc-windows-msvc.msi` |
| macOS 14 或更新版本，Apple 芯片 Mac | `MacinDecode-Spatial-Player-0.3.0-aarch64-apple-darwin.pkg` |

Windows 可直接运行 MSI 升级。Mac 版安装到 `~/Applications`。两个安装包均未正式签名，系统可能提示无法验证开发者。

**曲库升级**会保留播放列表和设置。首次打开旧版 v1 数据库时，播放器先创建备份，再升级到 v2。可在 **播放列表 → 管理播放列表 → v1 备份** 查看备份文件名。若需回退，请先阅读[恢复说明](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/docs/PLAYLISTS.md#数据库版本)。

### 本次更新

- **曲库与队列**　按专辑、艺人或歌曲浏览，搜索、收藏并编辑曲目信息。编辑只保存在曲库里，音频文件保持原样。右键选择 **下一首播放**，或在队列中拖动排序。
- **舞台与歌词**　点击 **歌词** 切换字幕、双行屏、歌词墙或独立歌词页，调整逐字高亮、译文和校时。双语显示时，译文字号最多为同一句原文实际字号的 75%。点击 **电平** 查看各对象和声道的读数。
- **聆听与控制**　新增听者视角、OSC `/ypr` 头部追踪和 Room 虚拟扬声器。可自定义快捷键，也能用耳机或系统媒体按键控制播放。界面语言可在 **设置 → 语言** 中切换。
- **视频导出**　新增 MP4 · HEVC Main 10 的 Dolby Vision 8.4（HLG）和 MOV · ProRes 422 的 SDR / HLG 选项。导出完整曲目时，可直接封装原始空间音轨，或同时保留双耳和原始两条音轨。片段和内置演示支持双耳或纯视频。
- **实验性 E-AC-3 / JOC 播放**　更新到 OpenJOC 0.23.0。若首个访问单元的对象无法绑定，整轨仍使用 I0 兼容声道播放，通常为 5.1。若 OpenJOC 拒绝载体配置，**舞台 → 码流 → 复制报告** 会提供六项新增诊断信息，帮助定位原因。

`.sha256` 用于校验安装包，`.json` 记录构建和测试信息，`gpac-*-source.zip` 提供随包 GPAC 组件的源码和构建说明。

[快速上手](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/README.md) · [用户手册](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/docs/MANUAL.md) · [相对 v0.2.0 的完整变更](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/compare/v0.2.0...v0.3.0) · [反馈问题](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/issues)

---

## English

MacinDecode Spatial Player **v0.3.0** adds a music library, an editable play queue and a choice of English or Simplified Chinese. Follow timed lyrics as objects move across the stage, or export a video from the listener’s point of view with the original spatial soundtrack.

### Download and upgrade

Quit the old player and choose one installer under **Assets** below. Both install for the current user without administrator privileges.

| Platform | Installer |
| --- | --- |
| Windows 11 on 64-bit Intel or AMD | `MacinDecode-Spatial-Player-0.3.0-x86_64-pc-windows-msvc.msi` |
| macOS 14 or later on Apple silicon | `MacinDecode-Spatial-Player-0.3.0-aarch64-apple-darwin.pkg` |

Run the MSI to upgrade on Windows. The Mac app installs in `~/Applications`. Both installers are unsigned, so your system may warn that it cannot verify the developer.

**Library upgrade.** The player keeps your playlists and settings. When it first opens a v1 database, it makes a backup before upgrading to v2. Find the file name under **Playlists → Manage playlists → v1 backup**. Read the [restore instructions](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/README.en.md#faq) before returning to an older version.

### What’s new

- **Library and queue.** Browse albums, artists and songs, search across the library, save favourites and edit track details. Edits stay in the library and leave your audio files untouched. Right-click a track to **Play next** or drag to reorder the queue.
- **Stage and lyrics.** Click **Lyrics** to choose subtitles, a two-line screen, a lyric wall or a full page. Adjust word highlighting, translations and timing. In bilingual layouts, translations use at most 75% of the fitted size of the original line. Click **Meters** to see object and channel levels.
- **Listening and controls.** Try the listener’s **POV**, OSC `/ypr` head tracking and virtual speakers in the Room renderer. Customize keyboard shortcuts or use headset and system media controls. Switch languages under **Settings → Language**.
- **Video export.** MP4 with HEVC Main 10 now supports Dolby Vision 8.4 (HLG). MOV with ProRes 422 supports SDR and HLG. Full tracks can keep the original spatial audio or include both binaural and original tracks. Clips and the built-in demo support binaural audio or video only.
- **Experimental E-AC-3 / JOC playback.** Updated to OpenJOC 0.23.0. If objects cannot be bound in the first access unit, the player still uses the I0 compatibility channels, usually 5.1, for the whole track. When OpenJOC rejects the carrier profile, **Stage → Stream → Copy report** includes six new diagnostic fields to help identify the cause.

The `.sha256` files verify the installers, the `.json` files record build and test details, and `gpac-*-source.zip` contains the source and build instructions for the bundled GPAC component.

[Quickstart](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/README.en.md) · [User manual](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/blob/v0.3.0/docs/MANUAL.en.md) · [Full changelog since v0.2.0](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/compare/v0.2.0...v0.3.0) · [Report an issue](https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/issues)
