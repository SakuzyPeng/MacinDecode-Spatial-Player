## 设置窗口的引擎页：SAF HRTF 和扬声器 / 系统（src/app.rs），以及 SOFA 和耳机配置文件
## 两个托管文件夹共用的文件列表。SAF VBAP、Triple Balance、SADIE II D1 是名称，不翻译。

## SAF HRTF。

hrtf-current-builtin = HRTF：内置 SADIE II D1
hrtf-current = HRTF：{ $name }
hrtf-builtin = 内置
hrtf-custom = 自定义 SOFA
hrtf-choose = 选择 SOFA…
hrtf-use-sadie = 使用 SADIE II D1
hrtf-refresh = 刷新 SOFA 文件夹
hrtf-folder = 文件夹
hrtf-filter = 筛选 SOFA 文件…

## 托管文件列表。

catalog-sofa-count = { $count } 个 SOFA 条目
catalog-hptf-count = { $count } 个 AutoEq 配置文件条目
catalog-sofa-scanning = 正在扫描 / 导入 SOFA…
catalog-hptf-scanning = 正在扫描 / 导入 AutoEq 配置文件…
catalog-clear-missing = 清除缺失项（{ $count }）
    .hint = 从这个列表中移除所有缺失的记录。
catalog-forget = 移除
catalog-forget-hint = 从列表中移除 { $path }
catalog-in-use = 使用中
catalog-available = 可用
catalog-missing = 缺失
catalog-unreadable = 无法读取

## 扬声器 / 系统。

speakers-discrete = 离散声道 → { $layout }
speakers-discrete-note = 扬声器布局由音源决定，对象渲染器和 LFE 复制设置不适用
speakers-atmos-label = 控制中心 Atmos 标签
    .hint = 仅用于 7.1.4 系统空间音频输出。改变的是系统对内容的识别，解码出的音频不变。
speakers-renderer = 扬声器渲染器
speakers-triple-unavailable = 此 Core 构建不支持 Triple Balance 播放：{ $error }
speakers-checking = 正在检查渲染器支持…
speakers-layout = 扬声器布局
speakers-8144-unconfirmed = 已保存的布局：8.1.4.4 · 默认端点尚未确认全部 17 个静态扬声器。请选择其他布局，或重新连接兼容的端点。
speakers-geometry = { $geometry } · 系统默认输出
speakers-metadata-compatibility = 元数据兼容
    .hint = 把超出范围的对象位置钳制到此布局内，并把头部锁定的对象按场景固定渲染。场景视图里仍显示原始元数据。
speakers-lfe-routing = LFE 路由
speakers-lfe-copy = 等功率复制
speakers-lfe-direct = 直通
speakers-lfe-note = 等功率复制只复制一路有声的 LFE。两路都有信号时，各自按原电平直通。
speakers-lfe-short = 只有一路有声时复制到另一路

speakers-geometry-title = 系统几何

catalog-current-hrir = 当前 HRIR
catalog-empty = 没有匹配的文件
catalog-selected = 已选用
catalog-import = 导入…
catalog-refresh = 刷新
catalog-none = 文件夹里还没有文件，导入后显示在这里
catalog-missing-title = { $count } 个文件缺失

speakers-objects-note = 对象按所选布局渲染
speakers-compatibility-note = 限制越界位置，头部锁定的对象按场景固定
speakers-atmos-note = 仅用于 7.1.4 系统空间音频，不改变解码结果

speakers-layout-note = 离散声道沿用音源布局
