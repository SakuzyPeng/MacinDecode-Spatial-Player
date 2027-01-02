"""The Chinese words of the README and manual pictures.

The two generators draw every picture once per language. They write their labels
in English and pass each through `label`, `title` or `description`; while
Chinese is being spoken those answer from the tables below. A label that is
missing here raises, so an English label cannot change without this file.

Names of controls are the ones the Chinese interface uses (i18n/zh-CN). One
English line is one Chinese line: SVG does not wrap, and the generators place
every line by hand.
"""

from contextlib import contextmanager
import re

LANGUAGES = ("en", "zh")
_language = "en"

LABELS = {
    # The scene
    "Object scene": "对象场景",
    "AC-4 · APAC · E-AC-3": "AC-4 · APAC · E-AC-3",
    "6 objects + LFE": "6 个对象 + LFE",
    "Position / height / level / history": "位置 / 高度 / 电平 / 轨迹",
    "Illustrative orbit": "示意动画",

    # playback-paths
    "Playback paths": "播放链路",
    "MODES / OUTPUT": "播放模式 / 输出",
    ".m4a · .mp4 · .caf": ".m4a · .mp4 · .caf",
    ".ac4 · .ec3 · .eac3": ".ac4 · .ec3 · .eac3",
    "Decoder": "解码器",
    "Objects or channels": "对象或声道",
    "+ LFE and metadata": "+ LFE 和元数据",
    "WINDOWS OBJECT PASSTHROUGH": "WINDOWS 对象直通",
    "Dynamic objects + static LFE": "动态对象 + 静态 LFE",
    "channels may use static speakers": "声道节目可改用静态扬声器",
    "Windows Spatial Audio": "Windows 空间声音",
    "the system renders each object": "由系统渲染每个对象",
    "Spatial endpoint": "空间音频设备",
    "Each object needs a dynamic slot on the device: up to 16 for AC-4 L3, 20 for L4.":
        "每个对象占用设备的一个动态对象槽位：AC-4 L3 最多 16 个，L4 最多 20 个。",
    "SYSTEM SPATIAL AUDIO": "系统空间音频",
    "Speaker bed": "扬声器床",
    "SAF VBAP or Triple Balance": "SAF VBAP 或 Triple Balance",
    "System spatializer": "系统空间化",
    "the system does the head tracking": "头部追踪由系统负责",
    "Selected output": "所选输出设备",
    "The bed leaves as many channels; the final two are formed outside the player.":
        "送出的是多声道，最终两声道在播放器之外生成。",
    "SOFTWARE BINAURAL": "软件双耳",
    "SAF HRTF or room": "SAF HRTF 或房间",
    "built in or your own": "内置或自选",
    "HpTF": "耳机补偿",
    "AutoEq · Bass · Tilt": "AutoEq · 低频 · 倾斜",
    "Output limiter": "输出限幅",
    "peak ceiling": "峰值上限",
    "Any stereo device": "任意立体声设备",
    "The one path that forms the two channels itself — which is why HpTF lives here alone.":
        "只有这条链路在播放器里生成两声道，所以耳机补偿只在这里可用。",
    "in the player": "播放器",
    "operating system": "操作系统",
    "output device": "输出设备",
    "Automatic: passthrough on Windows, system spatial on macOS":
        "自动：Windows 用对象直通，macOS 用系统空间音频",

    # reference-frames
    "Reference frames": "参照系",
    "IDs / SCENE vs HEAD": "编号 / 场景与头部",
    "Head forward": "头朝正前方",
    "The listener faces the dashed ray; each arc is a bearing from it.":
        "听者面朝虚线，每条弧是对象相对它的方位角。",
    "Head turned 45° to the right": "头向右转 45°",
    "Dashed: where object 2 was. Object 1 has not left its cell.":
        "虚线是 2 号对象原来的位置，1 号对象没有离开原来的格子。",
    "Scene relative": "场景固定",
    "room: same cell  ·  bearing: 100° → 55°": "房间位置：不变  ·  方位角：100° → 55°",
    "Keeps its place and gives up its bearing —": "位置不变，方位角改变",
    "this is what head tracking sounds like: the room stays put while you turn.":
        "头部追踪听起来就是这样：转头时，房间留在原地。",
    "Head locked": "头部锁定",
    "room: swung 45°  ·  bearing: 75° → 75°": "房间位置：转过 45°  ·  方位角：75° → 75°",
    "Keeps its bearing and gives up its place —": "方位角不变，位置改变",
    "it sounds unchanged as you turn, and only the picture moves.":
        "转头时听起来没有变化，只有画面里的它在动。",
    "Black number = scene relative · white number = head locked":
        "黑色编号 = 场景固定 · 白色编号 = 头部锁定",
    "System spatial audio cannot keep per-object head locking":
        "系统空间音频无法保留逐对象的头部锁定",

    # projection-modes
    "Projection": "投影",
    "ORTHO / PERSP": "ORTHO / PERSP",
    "Height is ignored, so each cube covers its own footprint.":
        "高度不起作用，方块正好盖住自己的足迹。",
    "Distance separates them, and the footprints come back.":
        "远近不同使两者错开，足迹重新露出来。",
    "The footprint carries gain by growing, so a quiet object's is narrower than its own cube":
        "足迹靠变大表示增益，所以安静对象的足迹比它自己的方块还窄",
    "visible either way": "两种投影都看得见",
    "hidden in ORTHO": "在 ORTHO 下被盖住",
    "The crossover is −18.8 dB. Below it only perspective separates the two —":
        "分界线是 −18.8 dB。低于它时，只有透视能把两者错开。",
    "by more the further the object sits from the view axis, so one near the axis stays covered.":
        "对象离视轴越远错开越多，靠近视轴的仍会被盖住。",
    "Straight down on the same four objects": "从正上方看同样的四个对象",
    "Everything at one height scales together; only height separates them":
        "同一高度的东西一起缩放，只有高度差能把它们分开",

    # head-tracking
    "Head tracking": "头部追踪",
    "SCENE vs HEAD / LIVE": "场景与头部 / 动画",
    "1  scene relative": "1  场景固定",
    "its arc opens and closes: the bearing you hear changes":
        "它的弧在张合：听到的方位在变",
    "2  head locked": "2  头部锁定",
    "its arc is rigid: the bearing you hear never changes":
        "它的弧不变：听到的方位始终不变",
    "The one that moves on screen is the one that does not move in your ears":
        "画面里动的那个，恰恰是听上去不动的那个",
    "Reduced motion shows the head forward": "减弱动态效果时，头朝正前方",

    # object-footprint
    "Object footprint": "对象足迹",
    "LVL / dBFS EXAMPLE": "LVL / dBFS 示例",
    "nameplate": "电平铭牌",
    "dBFS or LUFS-M, off by default": "dBFS 或 LUFS-M，默认关闭",
    "hairline ring": "细线外圈",
    "the gain the metadata asks for": "元数据要求的增益",
    "filled core": "实心内芯",
    "the level actually measured": "实际测到的电平",
    "Sounding": "有声",
    "Ring and core close together:": "外圈和内芯很接近：",
    "the object delivers about": "对象交出的电平",
    "what it was given.": "与给它的增益相当。",
    "Gained, empty": "有增益，没信号",
    "A wide ring around a small core:": "宽圈套着小芯：",
    "positioned, gained, and almost": "有位置、有增益，",
    "nothing in the track.": "轨道里却几乎没有信号。",
    "Silent": "静音",
    "The measured samples are zero.": "测到的采样全为零。",
    "The gain ring stays visible.": "增益环仍然留着。",
    "One decibel scale for both, with −60 dB at the floor":
        "两者共用一把分贝标尺，下限 −60 dB",
    "The core can never exceed the ring": "内芯不会超过外圈",

    # silent-objects
    "Persistently silent objects": "持续静音的对象",
    "FADE / dBFS EXAMPLE": "淡出 / dBFS 示例",
    "The plate reads the level, the core": "铭牌显示电平，",
    "answers the ring.": "内芯与外圈相呼应。",
    "Signal stops": "信号停止",
    "The readout turns to −∞ and the plate": "读数变成 −∞，铭牌变暗，",
    "steps back to a dim that stays readable.": "但仍看得清。",
    "After 2 s": "2 秒之后",
    "The plate is gone and the cube faint,": "铭牌消失，方块变得很淡，",
    "but the gain ring is still on the floor.": "增益环仍留在地面上。",
    "stays": "留着",
    "the signal stops": "信号停止",
    "2 s of silence, then a 0.6 s fade": "静音 2 秒，再用 0.6 秒淡出",
    "Fade persistently silent objects — off": "关闭“淡出持续静音的对象”",
    "The cube stays fully drawn and the plate rests at its dim; the Silent count disappears.":
        "方块保持完整，铭牌停在变暗的状态，“静音”计数消失。",
    "The silence clock keeps running, so switching back on finds each object where it is.":
        "静音计时照常进行，重新打开时，每个对象都处在它该有的状态。",
    "The plate dims the instant the readout turns to −∞": "读数一变成 −∞，铭牌立即变暗",
    "The gain ring never fades": "增益环从不淡出",

    # meter-row
    "Meter bank row": "电平表的一行",
    "LVL / METER BANK": "LVL / 电平表",
    "level": "电平",
    "the bar fills from the left": "横条从左侧填起",
    "peak": "峰值",
    "holds 1.6 s, then slides": "停住 1.6 秒，再下滑",
    "clip": "削波",
    "a sample reached full scale": "有采样达到满刻度",
    "number": "编号",
    "gain": "增益",
    "what the metadata asked for, on the same scale": "元数据要求的值，用同一把标尺",
    "Meter bank": "电平表",
    "L2": "L2",
    "Two units, one choice for everything": "两种单位，一处选择，处处生效",
    "dBFS — fast 30 ms levels with meter ballistics.": "dBFS：30 ms 快表，带表头弹道。",
    "LUFS-M — K-weighted 400 ms channel loudness, unballistic.":
        "LUFS-M：400 ms K 加权动量响度，不带弹道。",
    "The choice also sets the nameplates, footprints and trails.":
        "电平铭牌、足迹和轨迹也跟随这里的选择。",
    "A bar far short of the tick": "横条远远够不到增益刻线",
    "Positioned, gained, and nothing in the track — the same case the":
        "有位置、有增益，轨道里却没有信号。",
    "footprint shows, read exactly here instead of by eye.":
        "足迹里也能看出来，这里能读到准确数值。",
    "One row per object or channel, the LFE last": "每个对象或声道一行，LFE 在最下面",
    "Clipping is the one reading that is not weighted at all": "只有削波读数不加权",

    # trail-jumps
    "Object trails and jumps": "对象轨迹与跳变",
    "TRAIL EXAMPLE": "轨迹示例",
    "Travelled": "走过去",
    "Evenly spaced and nothing hollow, so every gap was crossed.":
        "间距均匀，没有空心方块：每一段都真的走过。",
    "Wider gaps are faster. Larger marks are where it was louder.":
        "间距越大移动越快，点越大当时越响。",
    "Jumped": "跳过去",
    "The same span over the same 400 ms, but it was never in":
        "同样 400 ms、同样的跨度，但中间从未经过。",
    "between. Two hollow ends, an arrow, and nothing joining them.":
        "两端空心，一个箭头，中间不连线。",
    "left here": "从这里离开",
    "appeared here": "在这里出现",
    "Two questions, and they are not the same one": "这是两个不同的问题",
    "Was it a jump? A fact, read from the file: a position update that takes no time at all.":
        "是不是瞬移？这是事实，由文件决定：位置更新不花任何时间。",
    "Is it worth a marker? A judgement the player makes: the two ends must be 0.3 apart "
    "in a room that spans −1 to 1.":
        "值不值得标？由播放器判断：房间坐标是 −1 到 1，两端至少相距 0.3。",
    "Fainter is older, larger was louder — the hollow marks show neither":
        "越淡越旧，越大当时越响。空心方块不表示这两项",
    "No line, because none of it was travelled": "不连线，因为这段路没有走过",

    # magnetic-grid
    "Magnetic coverage": "磁场覆盖",
    "MAG / COVERAGE": "磁校准 / 覆盖",
    "Back": "后",
    "Left": "左",
    "Forward": "前",
    "Right": "右",
    "Next motion": "下一步动作",
    "Turn it to its left": "把它向它的左边转",
    "The square is the field as the headset sees it, so it moves against":
        "小方块是耳机眼中的磁场方向，所以它与耳机反向移动。",
    "the headset. Follow the words to bring it into the outlined cell.":
        "按文字提示转动，把它移进带框的格子。",
    "Direction coverage": "方向覆盖",
    "25 / 48 directions · 212 readings": "25 / 48 个方向 · 212 个读数",
    "A full grid says every direction was read, not that the sensor is calibrated.":
        "网格填满只说明每个方向都读过，不代表传感器已经校准。",
    "one cell": "一格",
    "1/48 of the sphere: rows split by the sine of": "球面的 1/48：各行按仰角的正弦划分，",
    "elevation, so a full grid is a covered sphere": "所以填满网格就是覆盖整个球面",
    "target": "目标",
    "the nearest direction not read yet": "最近的一个还没读到的方向",
    "latest reading": "最新读数",
    "where the field points now, measured from": "磁场现在指向哪里，",
    "the centre the readings were fitted around": "以读数拟合出的中心为起点",
    "fill": "颜色深浅",
    "readings in the cell; the colour stops deepening at 6,": "格子里的读数个数，到 6 个就不再加深，",
    "so a well-read grid never looks further along than it is": "不会让人误以为进度更靠前",
    "Drawn in headset axes, through the sensor mounting": "按耳机的轴绘制，已计入传感器安装方向",
    "Every number is a reading, not a verdict on the sensor": "每个数字都只是读数，不是对传感器的评判",

    # magnetic-turn
    "Following the instruction": "照提示转动",
    "MAG / FIELD vs HEADSET": "磁校准 / 磁场与耳机",
    "The field 50° right of forward": "磁场在正前方右侧 50°",
    "field": "磁场",
    "The grid's row just below the horizon": "网格中地平线下方的那一行",
    "The square sits where the page shows the field.": "小方块就是页面上显示的磁场方向。",
    "“Turn it to its left” · turned 30°": "“把它向它的左边转” · 转了 30°",
    "Dashed: where the square was. It went right.": "空心框是小方块原来的位置，它向右移了。",
    "The field": "磁场",
    "room: fixed  ·  bearing: 50° → 80°": "房间位置：不变  ·  方位角：50° → 80°",
    "Keeps its place and changes its bearing —": "位置不变，方位角改变",
    "the headset turned; the Earth's field did not.": "转动的是耳机，地磁场没有动。",
    "The square": "小方块",
    "column 7 → 8  ·  moved right": "第 7 → 8 列  ·  向右移",
    "Shows that bearing, so it moves against the turn —": "它显示的就是这个方位角，所以与转动方向相反",
    "follow the words, not the square.": "照文字转，不要追着小方块转。",
    "The instruction names the headset's motion": "提示说的是耳机该怎么动",
    "Drawn on a head for its facing; turn the headset in your hands":
        "画成头部只为表示朝向，实际是拿在手里转",

    # mounting-check
    "Mounting check": "安装检查",
    "NOD / SHAKE / TILT": "点头 / 摇头 / 歪头",
    "Nod": "点头",
    "Look up, then return to level": "抬头向上看，然后回到水平",
    "turns about Right  ·  reads as Pitch": "绕“右”轴转动  ·  读作俯仰",
    "Shake": "摇头",
    "Up": "上",
    "Turn to look left, then return to centre": "转头向左看，然后回到正中",
    "turns about Up  ·  reads as Yaw": "绕“上”轴转动  ·  读作偏航",
    "Tilt": "歪头",
    "Tip your head toward your right shoulder": "把头歪向右肩，然后回正",
    "turns about Forward  ·  reads as Roll": "绕“前”轴转动  ·  读作翻滚",
    "You nod and the listener tilts": "你点头，画面里的听众却在侧倾",
    "The sensor axis is assigned to the wrong head direction. "
    "The three motions together name all three.":
        "说明传感器轴对应错了头部方向。做完三个动作，就能定出全部三个轴。",
    "Each motion turns about one head axis": "每个动作只绕一个头部轴转动",
    "Move at least 20° and in one direction only": "幅度至少 20°，只朝一个方向动",

    # hptf-response
    "Headphone response": "耳机补偿曲线",
    "HpTF / EXAMPLE": "HpTF / 示例",
    "1k": "1k",
    "10k": "10k",
    "20 Hz": "20 Hz",
    "20k": "20k",
    "headroom": "余量",
    "what you hear": "实际听到的",
    "the profile with its preamp,": "配置和它的前级增益，",
    "plus Bass and Tilt": "加上低频和倾斜",
    "the profile alone": "配置本身",
    "as the file has it, drawn once": "文件原来的样子，",
    "you turn a knob": "动了旋钮才会画出",
    "the one you point at": "指针停着的那一份",
    "another profile, to compare": "用来对比的另一份配置，",
    "while this one keeps playing": "试听仍用当前这份",
    "above full scale": "高出满刻度",
    "Automatic trim lowers the whole": "自动衰减会把整条曲线",
    "curve until this is gone": "压低，直到这块消失",
    "Without it the output limiter": "不开自动衰减时，",
    "still catches the peaks.": "输出限幅仍会接住峰值。",
    "Here Bass is at +4 dB": "图中低频调到 +4 dB",
    "An example, not a real headphone": "示例数据，不对应任何真实耳机",

    # room-input
    "Objects in the room": "对象怎样进入房间",
    "ROOM RENDERER / OBJECT INPUT": "房间渲染器 / 对象输入",
    "Direct": "直接渲染",
    "Each object sounds from its own place,": "每个对象从自己的位置发声，",
    "and the room answers it there.": "房间按那个位置产生反射。",
    "Virtual speakers": "虚拟扬声器",
    "Objects are mixed to fixed speakers first,": "先把对象混到固定的扬声器，",
    "and the room plays those speakers.": "再由房间渲染这些扬声器。",
    **{name: name for name in ("L", "C", "R", "Lss", "Rss", "Lrs", "Rrs")},
    "front": "前",
    "direct sound": "直达声",
    "one reflection of many": "众多反射中的一条",
    "object to speaker · thicker lines mean higher gain": "对象送往扬声器，线越粗增益越高",
    "Seen from above; heights left out": "俯视图，省略了高度",
    "Channel programmes keep their own layout either way":
        "离散声道节目始终沿用自己的布局",
}

# Title and description, by the English title. Screen readers use them, and the
# pictures' alt text in the documents says the same in short.
_PLAYER = "MacinDecode Spatial Player — "
DESCRIPTIONS = {
    _PLAYER + "spatial object scene": (
        "空间对象场景",
        "六个橙色音频对象围绕着一位方块听者，房间地面带网格。两个在盘旋，四个静止不动。短轨迹显示最近的位置，"
        "竖线把对象连到地面：细线外圈是增益，实心内芯是电平。这是循环播放的示意动画，系统开启减弱动态效果时显示静止画面。"),
    _PLAYER + "playback paths": (
        "播放链路",
        "播放器自己的 AC-4、APAC 和 E-AC-3 解码器供给三条输出链路。Windows 对象直通把动态对象和静态 LFE 交给 Windows 空间声音。"
        "系统空间音频用 SAF VBAP 或 Triple Balance 渲染扬声器床，再交给系统空间化。软件双耳用 HRTF 或建模房间渲染，"
        "经过耳机补偿和输出限幅，送到任意立体声设备。前两条链路在形成两声道之前就离开了播放器，所以耳机补偿只在软件双耳里可用。"),
    _PLAYER + "reference frames": (
        "参照系",
        "同样两个对象，听者先朝正前方，再向右转 45 度。场景固定的对象留在房间原处，相对听者的方位角从 100 度变成 55 度，"
        "头部追踪听起来就是这样。头部锁定的对象方位角始终是 75 度，在房间里的位置跟着头转动，听起来没有变化，只有画面在动。"
        "前者的编号是黑色，后者是白色。"),
    _PLAYER + "orthographic and perspective": (
        "正交与透视",
        "从正上方用两种投影看同样的四个对象。地面足迹靠变大表示增益，低于 −18.8 dB 的对象足迹比方块还窄。"
        "正交投影把方块和它正下方的足迹画在同一处，这些足迹完全被盖住。透视按距离缩放，让方块从足迹上错开，离视轴越远错开越多，足迹于是重新露出来。"),
    _PLAYER + "head tracking": (
        "头部追踪",
        "听者左右转头。场景固定的对象留在房间原处，从听者朝向到它的弧在张合，听到的方位在变，头部追踪听起来就是这样。"
        "头部锁定的对象跟着头在房间里转动，它的弧角度始终不变，所以听起来不动，只有画面在动。系统开启减弱动态效果时，头朝正前方。"),
    _PLAYER + "the object footprint": (
        "对象足迹",
        "开启动态足迹后，对象的地面标记在同一把分贝标尺上带有两个读数：细线外圈是元数据要求的增益，实心内芯是实际测到的电平。"
        "下面是三种情形：外圈和内芯接近的有声对象；有位置有增益但几乎没有信号、宽圈套着小芯的对象；"
        "内芯缩到 −60 dB 下限、读数为负无穷的静音对象。图中以 dBFS 为例，在电平表里选择 LUFS-M 后，铭牌、足迹和轨迹也一起改变，包括 LFE。"),
    _PLAYER + "persistently silent objects": (
        "持续静音的对象",
        "静音对象的三个阶段。有声时，铭牌显示电平，足迹内芯与增益环相呼应。信号停止后，读数变成负无穷，铭牌变暗。"
        "静音两秒、再淡出 0.6 秒后，铭牌消失，方块变得很淡，增益环仍留在地面上，因为有增益而没有信号正是值得看见的故障。"
        "关闭淡出时，方块保持完整。图中以 dBFS 为例，选择 LUFS-M 时按动量响度的窗口判断。"),
    _PLAYER + "a meter bank row": (
        "电平表的一行",
        "放大并标注的电平表一行：对象编号；从左侧填起、表示实测电平的横条；同一把标尺上表示元数据增益的刻线；"
        "停住 1.6 秒再下滑的峰值标记；采样达到满刻度时右端的红段；最右边是读数。旁边是电平表的实际布局：顶部并排 dBFS 和 LUFS-M，"
        "选择对每一行和场景都生效；中间每个对象一行；最下面固定两行 LFE，图中第二行没有声道。其中一行的横条远远够不到增益刻线，"
        "说明对象有位置有增益，轨道里却没有信号。"),
    _PLAYER + "object trails and jumps": (
        "对象轨迹与跳变",
        "同一个房间、同样 400 毫秒内的两条轨迹。第一条全是实心方块，间距均匀，说明对象真的走过，间距就是速度，方块大小随当时的电平变化。"
        "第二条的方块挤在两侧，正对空隙的两个是空心线框，离开的那一端有一个短箭头指向去处。两个空心方块之间不连线，因为这段距离没有走过："
        "元数据把对象瞬间挪了过去。是不是瞬移由码流决定，值不值得标由播放器的门槛决定。每个点还在地面网格上投下一个更小的影子，"
        "视角贴近地面时靠它判断路径的位置。"),
    _PLAYER + "magnetic coverage grid": (
        "磁场覆盖网格",
        "磁校准页的覆盖网格放大图。十二列方位从正后方经左、前、右回到正后方，四行按仰角的正弦划分，以 +30、0、−30 度为界，"
        "每格都是球面的四十八分之一。正前方那一列和地平线画得更重。格子随读数加深，到六个为止。带框的空格是目标，也就是最近的一个还没读到的方向，"
        "旁边的小方块是最新读数。网格下方是页面上的两项：下一步动作“把它向它的左边转”，以及已读的方向数，它不代表传感器已经校准。"),
    _PLAYER + "following a magnetic instruction": (
        "照磁校准提示转动",
        "照提示“把它向它的左边转”转动前后的两个房间。地磁场画成固定在房间里的箭头，起初在耳机正前方右侧 50 度。"
        "把耳机向左转 30 度，磁场留在原地，相对耳机的方位角从 50 度变成 80 度。每个房间下面是读到磁场的那一行网格："
        "耳机向左转，表示最新读数的小方块却向右移了一列，进入带框的格子。小方块显示的是耳机眼中的磁场，所以总与耳机反向移动，该怎么动以页面文字为准。"),
    _PLAYER + "the mounting check": (
        "安装检查",
        "安装检查的三个动作，以及各自绕着转动的头部轴。点头是抬头向上看，绕指向右方的轴转动，读作俯仰。"
        "摇头是转头向左看，绕指向上方的轴转动，读作偏航。歪头是把头歪向右肩，绕指向前方的轴转动，读作翻滚。"
        "点头却显示成侧倾时，说明传感器轴对应错了头部方向。"),
    _PLAYER + "the headphone response": (
        "耳机补偿曲线",
        "耳机补偿页的响应曲线，用一份示例配置画出，从 20 Hz 到 20 kHz。实线是实际听到的：配置和它的前级增益，再加 4 dB 低频。"
        "虚线是配置本身。较淡的线是指针停着的另一份配置，用来对比。水平线是 0 dBFS，它到曲线的距离就是余量。"
        "低频段的实线高出满刻度，用红色标出，自动衰减会把整条曲线压低来消除它。"),
    _PLAYER + "objects in the modelled room": (
        "对象怎样进入房间",
        "建模听音室的两张俯视图，听者在中间，有两个对象。直接渲染时，每个对象从自己的位置发声，实线直达听者，"
        "经过最近墙面的虚线代表反射。使用虚拟扬声器时，1 号对象送到左前、中置和两侧环绕，2 号对象送到两侧和后方的四只环绕。"
        "点线越粗，增益越高。房间渲染 7.1.4 布局中这六只有信号的扬声器。"),
}

# Units and toolbar words that stand as they are, next to figures and signs.
_NEUTRAL = re.compile(r"dBFS|dB|LUFS-M|ORTHO|PERSP")


@contextmanager
def speaking(language):
    """Draw in `language` for the length of the block."""
    global _language
    assert language in LANGUAGES, language
    before, _language = _language, language
    try:
        yield
    finally:
        _language = before


def label(english):
    """One label, or KeyError naming the line that has no translation yet."""
    if _language == "en" or not re.search(r"[A-Za-z]", _NEUTRAL.sub("", english)):
        return english
    return LABELS[english]


def title(english):
    return english if _language == "en" else _PLAYER + DESCRIPTIONS[english][0]


def description(english_title, english):
    return english if _language == "en" else DESCRIPTIONS[english_title][1]


def fonts(stack):
    """Chinese faces before the generic one, which may bring Japanese forms."""
    if _language == "en":
        return stack
    return stack.replace("sans-serif", "PingFang SC,Microsoft YaHei,Noto Sans CJK SC,sans-serif")


def language_attribute():
    return "" if _language == "en" else ' lang="zh-CN"'


def filename(name, language):
    if language == "en":
        return name
    stem = name[:-4] if name.lower().endswith(".svg") else name
    return f"{stem}.{language}.svg"
