# MaxProbe · Windows 上的 AirPods 头追实验

这个独立控制台程序用于验证耳机在播放时能否持续发送头部姿态，也可以试听转头时声像变化有多快。它会把真实姿态发往 MacinDecode 的 OSC 输入。无需替换播放器。

## 运行

适用于 Windows 11 x64、一只可独立切换的 USB 蓝牙适配器和已配对的 AirPods Max 2 或 AirPods Pro 3。测试机使用 [usbip-win2 0.9.8.1](https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1)。不用关闭安全启动。开始前备好有线输入设备，退出其他接管蓝牙适配器的程序。

双击 `MaxProbe.exe`，按一次字母选择测试。

| 按键 | 耳机 | 测试 |
| --- | --- | --- |
| P | Pro 3 | 蓝牙立体声测试音 + 头追 |
| A | Pro 3 | 只发头追，供播放器使用 |
| T | Max 2 | USB-C 测试音 + 蓝牙头追 |
| S | Max 2 | 只发蓝牙头追，供播放器使用 |
| U | Max 2 | 只播放 4 秒 USB-C 测试音，不切换蓝牙驱动 |

**启动头追时会请求管理员权限，临时切换蓝牙适配器驱动。** 其他蓝牙设备可能掉线。不要在依赖蓝牙键鼠控制的机器上运行。程序发现已配对的经典蓝牙 HID 时会停止。程序不安装常驻服务，不会启用麦克风。

1. 戴好耳机，等控制台出现持续变化的频率和角度。正视前方按 `R` 回中。若耳机未连上，可按 `C` 重试。
2. 左右转头时，520 Hz 测试音的左右声像随偏航反向移动。测试音很轻，只有简单的左右增益变化。Max 2 测试请先拔线，待跟踪稳定后再接 USB-C，观察 `USB PLAY` 和姿态是否同时出现。
3. 需要双耳渲染时，选 A 或 S。在播放器里选择 **软件双耳 → 头部追踪 → OSC 头追（/ypr）**，保留 `127.0.0.1:8000`。程序发送单条 `/ypr ,fff`，单位为度。端口只在本机使用。
4. **按 Q 停止并等驱动恢复完成。** 菜单启动的测试最长 180 秒。避免强制结束进程或在测试时休眠。若异常退出，退出其他代理后，在本目录的管理员终端运行 `.\MaxProbe.exe --restore-bluetooth`。原驱动已恢复但适配器仍不可用时，可用 `.\MaxProbe.exe --repair-bluetooth` 重新枚举原端口，必要时重启 Windows。恢复依据保存在 `%ProgramData%\MaxProbe\bt_driver_backup.txt`。

## 读数

- `ACL 1` 表示已建立经典蓝牙链路，`AAP 1` 表示控制通道已打开。程序只在识别到耳机公布的 `devmotion6` 后请求姿态。RT 是收到的传感器协议包计数，Hz 是已解析姿态的到达率。
- `PLAY` 表示本程序的 WASAPI 缓冲正在消耗帧，`seen` 表示检测到端点。程序只向指定耳机端点播放，不向默认扬声器回退。只发头追时不统计其他应用播放的帧。
- 在收到姿态时检查最近 100 ms 是否有音频帧被消耗，姿态间隔达到 100 ms 时重新计算连续时长。角度以回中参考为准，实际佩戴时仍需核对三轴方向。采样率、WASAPI 缓冲长度都不能替代转头到听到声音的端到端延迟测量。

## 一次 Windows 11 实机测试

| 路径 | 观测结果 |
| --- | --- |
| Max 2 蓝牙 | 服务 6。稳定区间约 20 秒收到了 1,002 个有效 OSC 包。 |
| Max 2 蓝牙后接 USB-C | 收到 2,095 个姿态样本后耳机断开蓝牙（`0x13`），USB 开始播放。重连寻呼超时（`0x04`），同步样本数为 0。先插线再连蓝牙也未成功。[蓝牙控制器错误码](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core_v7.0/out/en/architecture,-change-history,-and-conventions/controller-error-codes.html) |
| Pro 3 蓝牙立体声 | 服务 16。启动时出现短暂断流，重试后 96.45 秒内有 9,691 个同步样本。另用本机 OSC 接收端在其中 30 秒内收到了 3,017 个包。主观听感仍有明显滞后。 |

这些观察限于这次设备、固件和连接方式，未验证 USB 私有传感器协议。Pro 3 试听时用户开启了 [MagicPods 低延迟音频](https://help.magicpods.app/headphones/apple-airpodspro3/#low-audio-latency)。该功能针对暂停后再次播放的等待时间。本次没有做开关对照，也没有进行声学延迟测量。

## 从源码构建

在 Windows 源码目录使用 Python 3.9 或更新版本运行 `python build.py`。脚本检查 [PodPC v0.11.1](https://github.com/jallkay/PodPC/tree/v0.11.1/hci) 的压缩包 SHA-256，在临时目录适配其 MIT 许可的 HCI 传输代码，用系统 .NET Framework 的 C# 编译器生成 `out\MaxProbe.exe` 和许可证。也可用 `--archive` 指定同版本 codeload tar.gz 文件。分发时保留许可证和第三方声明。

```text
MaxProbe.exe --selftest
MaxProbe.exe --check [--pro3]
MaxProbe.exe --usb-test [秒数]
MaxProbe.exe --run [秒数] [--pro3] [--tone]
```

自检和检查不切换驱动。命令行头追默认 120 秒，可选 1–600 秒。未指定 `--pro3` 时只选 Max 2，未指定 `--tone` 时只发姿态。退出码 0 表示运行成功，1/2 表示执行或参数错误，3 表示 USB 测试没消耗音频帧，4 表示头追没有有效样本。同步是否成功以结束时的重叠统计为准。

传感器协议参考 [AAP Head Tracker](https://github.com/FIocker/aap-head-tracker) 和 [AirPods Native](https://github.com/Gumko/airpods-native-win)。探针只在本进程解析运动报告，关闭通用代理命名管道，不保存原始数据。播放器的协议说明见 [OSC 头追](../../docs/MANUAL.md#osc-头追)。
