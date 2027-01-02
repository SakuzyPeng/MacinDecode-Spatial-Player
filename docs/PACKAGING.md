# 安装包与 CI

Windows 发布当前用户 MSI，程序载荷是一个自包含 EXE，加上它旁边的 `video-export/` 导出运行时。macOS 发布 Apple Silicon PKG，安装到 `~/Applications`；`.app` 内只有主程序、Info.plist、图标、`Contents/Frameworks/video-export/` 导出运行时和 ad-hoc 签名资源，最低系统为 **14.0**。导出运行时是唯一允许的随包动态库，文件清单固定在 `scripts/export_runtime.py` 的 `NAMES`，见[视频导出运行时](#视频导出运行时)。

Windows 程序安装到 `%LOCALAPPDATA%\Programs\MacinDecode Spatial Player`。Rust 与全部自建 C/C++ 库使用静态 CRT；MacinRender（含 Rust 数值内核）和 SQLite 编入主程序。macOS 渲染和头追代码同样静态链接，Accelerate、CoreMotion 等系统框架继续动态链接。用户数据库、播放列表、设置及自定义 SOFA 的存储格式不变。

Windows 每次构建生成新的 ProductCode，保留固定 UpgradeCode 和组件身份（改名时的一次例外见下节）；即使版本号相同，新 MSI 也能在事务内替换之前的预览构建，不要求先手动卸载。相同版本之间不区分构建先后，较低的 X.Y.Z 仍禁止覆盖较高版本；正式发布仍应递增版本号。再次打开同一份 MSI 会提供修复／卸载入口。安装界面包含准备、执行进度和完成页面，执行进度订阅 Windows Installer 的实际事件，并显示删除文件、快捷方式、注册信息等阶段；载荷只有一个 EXE 和几份导出动态库，进度可能跳跃，不代表剩余时间。

## 改名后的身份

应用从 MacinDecode AC-4 Player 改名为 MacinDecode Spatial Player，可见名称、可执行文件
`macindecode-spatial-player`、应用 ID / macOS bundle ID `com.macinrender.macindecode-spatial-player`、
安装目录、开始菜单快捷方式和 `HKCU\Software\MacinDecode\SpatialPlayer\Installer` 一起换名。
数据目录跟着应用 ID 换位置，首次启动由播放器复制旧目录，规则见 [STORAGE.md](STORAGE.md#从旧应用-id-迁移)。

- **UpgradeCode 不变**：`package.py` 的 `guid("upgrade")` 仍由旧 ID `com.macinrender.macindecode-ac4-player`
  派生，`test_packaging.py` 钉住其值。新 MSI 因此按 MajorUpgrade 先卸掉旧产品（旧目录、快捷方式、注册表值），
  再装到新目录，不会并排出现两个产品。
- **组件 GUID 改变**：组件的键路径和文件路径都变了，按 Windows Installer 组件规则必须换新 GUID，因此
  `guid("executable")` 改由新 ID 派生。
- **macOS 没有升级关系**：PKG 的标识也换成新 ID，安装到 `~/Applications/MacinDecode Spatial Player.app`；
  旧 `.app` 不会被删除，权限（蓝牙、运动）按新 bundle ID 重新询问。PKG 不带脚本，这一步留给用户。

## 构建

Windows 使用 Python 3.12、MSVC、.NET SDK；macOS 使用 Python 3.11+ 和支持 C++20 stop_token 的 Apple 工具链。CI 固定 Xcode 26.3、CMake 4.2.3（Windows runner 带 VS 2026，其生成器自 CMake 4.2 起才有）、cargo-about 0.9.2 和 WiX 5.0.2。

WiX UI 扩展同样锁定为 5.0.2，缓存于 `.ci-tools/`。仅引用标准 MSI 对话框和错误／进度文本，不引入可执行的 CustomAction。

```sh
python scripts/package.py --target x86_64-pc-windows-msvc
python3 scripts/package.py --target aarch64-apple-darwin
```

脚本为完整默认 feature 准备构建输入：从锁定的 Core 提交取得并生成 ETSI 规范表，由 Cargo 从锁定的 MacinRender 提交构建 C ABI（`mradm-capi`）及其 C/C++ 岛，并检出同一提交供取许可证原文；`crates/video-export` 的构建脚本取得按 SHA-256 校验的 FFmpeg SDK，并从同样校验过的源码编译 GPAC；OpenJOC 由 Cargo 从锁定的 git 提交取得，不需要额外输入。使用仓库固定的 Rust 1.98。规范表与源码位于被忽略的 `.ci-inputs/`，不作为发布资产。

已有合法输入可通过 `MACINDECODE_AC4_SPEC_DIR`、`MACINRENDER_SOURCE_DIR` 指定。CI 使用锁定输入；本地覆盖只适合开发，构建清单会记录实际原生提交；它必须与 `MACINRENDER_SOURCE_DIR` 的提交相同，否则打包失败。

许可报告包括 Rust 依赖、播放器 MIT 许可、Noto CJK 与 Fusion Pixel 字体、APAC 的代码与数值表声明、SQLite、MacinRender 原生第三方许可，以及 FFmpeg 和 GPAC 的 LGPL 声明与对应源码地址，并内嵌于 **设置 → 关于**。OpenJOC 的七个 crate（含 `vendor/` 下的两份副本）必须以 Apache-2.0 出现在 cargo-about 报告中，缺任何一个打包即失败。图标沿用 `assets/icons/`，不另建一套品牌资源。

打包工具与稳定许可输入放在 `.ci-tools/`，避免 Cargo 缓存清理破坏 .NET 工具结构。Core 的 Rust crate 与播放器同一个 Cargo 依赖图，其许可由 cargo-about 一并列出；原生许可 bundle 覆盖岛的 C/C++ 第三方库。打包后解包核对文件和哈希，再搬移完整程序载荷运行 SQLite/设置检查、各渲染器的实际 Scene 提交与播放进度（SAF VBAP、SAF 双耳、7.1.4／9.1.6／22.2 的 Triple Balance、内置房间）及图形窗口。分别采集原生渲染与窗口初始化的加载证据，只允许系统组件、显卡驱动和[视频导出运行时](#视频导出运行时)清单内的随包动态库。检查通过才输出 `dist/` 的安装包、校验和和构建清单。失败日志保存在 `target/packaging-failures/`。

## CI 与发布

Cargo 缓存仅在任务成功完成后保存，确保包含 Release 构建结果；`v3-cargo-native` 前缀对应岛由 `mradm-islands-sys` 在 Cargo 构建目录内编译的布局。首次运行需重新填充，后续主线、PR 和发布构建可以复用 GitHub 允许其访问的缓存，成功的 PR 运行也会保存本 PR 的缓存。

岛的 CMake 产物位于 Cargo 构建目录，测试、Clippy 与 Release 各编译一次，随 rust-cache 一起缓存。Cargo 并行数按运行器 CPU 数量设置，上限为 4；岛内 CMake 编译（`CMAKE_BUILD_PARALLEL_LEVEL`）上限为 2，避免两层并发耗尽内存。Windows 精确命中 Rust 缓存时，发布阶段使用 2 路并行：依赖已编译，此时主要剩下播放器的 ThinLTO，实测 4 路反而更慢。冷构建仍使用最多 4 路并行编译依赖。并行度在缓存恢复后设置，不参与构建缓存身份。

AC-4 规范表随固定 Core 提交缓存，复用前核对提交号和三个表文件的 SHA-256；缺失、变化或生成失败都会失效。缓存命中时保留文件时间，避免相同表数据触发解码器重编译。Core 的构建脚本仍校验锁定的表摘要。UI 字体保存在 `.ci-tools/fonts`，各 Cargo profile 复制校验通过的字体，并发下载由文件锁协调。

许可证工具 `cargo-about` 按运行器平台、目标架构和脚本中的锁定版本独立缓存，版本校验通过后立即保存，不等待播放器构建结束。缓存只包含工具二进制，许可证清单每次重新生成。工具准备单列为 CI 步骤，避免其首次编译时间混入安装包构建。

PR、main 推送和手动执行使用同一 Windows x64 / macOS ARM64 矩阵，运行格式检查、workspace 测试、工作区外的 `vendor/egui-wgpu` 测试、Clippy、`scripts/test_*.py` 打包回归、完整构建、窗口与安装生命周期检查。硬件和真实媒体测试仍按原文档单独运行，不用空输出测试替代实际听验。

Core 源码及其 Rust 构建目录随当前原生提交缓存。发布清单以 `native_numerics` 记录当前数值后端，静态库和系统依赖的运行时核验继续执行。

Windows 打包回归还使用独立产品 GUID、注册表键和临时安装目录复现同版本重打包的 1638 错误，并验证旧标识迁移、同版本内容替换、同包重开、修复、跨版本升级、禁止降级和卸载。实际应用的 CI 生命周期检查另外覆盖同版本替换后的用户数据保留。静默安装测试不能替代交互界面的人工验收。

应用在 macOS 使用 ad-hoc 签名，MSI/PKG 本轮未正式签名。PKG 只启用当前用户安装域，无安装脚本；MSI 只写当前用户安装记录。安装器不修改业务数据。

`vX.Y.Z` 标签必须匹配包版本和干净提交。两平台通过后创建预发布 Release 草稿，重复运行可以更新草稿，不能覆盖已公开版本。不同版本的安装器保持稳定身份、支持修复和升级并阻止降级。生命周期升级夹具复用同一程序并提高安装器版本，只验证安装器和数据保留行为。

严格的干净系统、最低系统版本、普通账户和真实音频/头追设备验收仍需实机进行；GitHub runner 预装开发工具，清理 PATH 的测试仅用于发现部署依赖泄漏。

## 视频导出运行时

`video-export` feature 只在 `aarch64-apple-darwin` 与 `x86_64-pc-windows-msvc` 上生效。`crates/video-export/build.rs`
调用 `scripts/prepare_video_export.py`，从本仓库的 GitHub Release `video-export-sdk-ffmpeg-9.1-r3` 下载对应目标的 SDK
压缩包，核对脚本里固定的 SHA-256 后解到被忽略的 `.ci-inputs/video-export/`，命中标记时直接复用；再以 SDK 头文件
编译 `native.c` 为 `writer` 垫片，与 FFmpeg 9.1 的 LGPL 动态库一起放进 Cargo `OUT_DIR/video-export`。CI 将
`.ci-inputs/video-export/` 与 Cargo 构建目录一起缓存。缓存键包含目标平台、Xcode 版本标记以及
`crates/macinrender/Cargo.toml` 、`scripts/prepare_video_export.py`、`scripts/prepare_gpac.py` 和 GPAC 构建配方的哈希。没有网络又没有缓存时，
默认 feature 的构建会失败。去掉 `video-export` 即可构建不含导出的版本。

`scripts/prepare_gpac.py` 校验并缓存 GPAC 26.02.0 源码压缩包，用 CMake 原生编译 `libgpac` 和独立的 `remux` 动态库。
只保留本地文件、ISO BMFF 编辑和所需的帧解析器，关闭网络、动态插件和 GPAC 的 FFmpeg 依赖。
构建配方保留 MOV 中 ALAC 的 QuickTime v1 配置。解压目录及中间文件在构建结束时清理。
安装包旁的 `gpac-*-source.zip` 包含校验过的上游源码、修改、构建脚本及替换说明。发布脚本核对清单中的 SHA-256 并一同上传。
原轨和双轨导出按需加载这个模块，播放和普通双耳导出沿用原有路径。

`package.py` 从本次 Cargo 调用的构建脚本输出里找到这一目录（`export_runtime.build`），按 `NAMES` 精确复制到载荷：
Windows 为 EXE 旁的 `video-export/`，macOS 为 `Contents/Frameworks/video-export/` 并逐个 ad-hoc 签名。MSI、`.app`
和解包后的载荷都要求文件集合与 `NAMES` 完全一致。运行时加载证据检查只放行这一目录里的这些文件，其他应用旁、
构建目录或 Homebrew 中的动态库仍然拒绝。

图形窗口检查（`--smoke-test`）会校验打包的 ProRes 编码器、GPAC 动态库加载及 ABI 版本，
再用内置 Demo 导出一段 256×144 的 ProRes SDR 短片（`prores: true`、`hdr: false`）。任一步失败，报告中的
`video_export` 都会设为 `false`，打包失败。这项检查不覆盖 HEVC 或 Dolby Vision。要验证这两条路径，可在具备 GPU、
HEVC Main 10 编码器、`ffmpeg` 和 `ffprobe` 的机器上单独运行
`cargo test export::tests::export_demo_and_real_media -- --ignored`。

## 静态链接边界

播放器直接使用固定版本的 C ABI，FFI 仍封装在独立 crate，主程序禁止 unsafe。`mradm-islands-sys` 的链接清单提供有序的传递链接输入；构建脚本审计清单，拒绝 DLL 导入库和第三方动态库（导出运行时不在链接清单内，由 `libloading` 在运行时按需加载），最终安装包再检查 PE 普通／延迟导入或 Mach-O 架构、依赖及签名。安装检查（`--check-install`）用空输出渲染，不打开音频设备，也不采集头追或请求运动权限。

`python scripts/package-player.py` 保留独立程序载荷的打包入口，自动嵌入许可并执行相同的依赖和运行检查，构建清单放在载荷外侧。正式安装包仍使用 `scripts/package.py`，生成 MSI／PKG、SHA-256 和含静态构建信息的清单。

默认功能从公开 HTTPS Git 地址获取锁定提交的 posebridge-core，无需新增凭据。传感器库静态编入播放器；macOS Info.plist 包含 NSBluetoothAlwaysUsageDescription，启动/安装检查不扫描设备。它的许可纳入关于页的许可报告；不添加 PoseBridge CLI 或 DLL。
