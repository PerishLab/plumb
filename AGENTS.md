# Plumb

开工与交付前阅读 [PerishLab 交付治理](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)。组织级 Issue、拉取请求与验收政策以它为准。

## Question

源与工具权威变化时，多代理会话如何让仓库结构、锁、Guard 证明与发布标记保持为真？Plumb 把同一套可执行骨架带到每个仓库。实践定型后只保留一个默认，产品只声明身份与取值。

## Responsibility

Plumb 拥有仓库声明、Doctor 观测、Guard 暂存树证明、锁与不可变发布标记，携带规则、Cookbook 和资产，并提供实例身份及 Brand、Windtun 静态检查。
本仓库是骨架的活体标本。原型建成并发布才算标本，未行使的契约须明示。先交付检查，再交付生成器，保持每个元素可拆除。

## Invariants

### 声明与规则

- 产品只在 `plumb.toml` 的 `[identity] ns` 命名一次，等于仓库名。
- `[layout]` 声明座位与文件。Rust 成员在 `crates/*`。没有仓库声明时 Doctor 记为 blind，Guard 拒绝证明。
- 运行时位置由 `plumb::seat` 解析，编译期非规则回退用 `plumb::seat::resource!` 携带。
- `catalog.toml` 定义要求，`taxonomy.toml` 归档。`atoms/` 判断，`suites/` 只选择。停止判定的规则退出目录。
- 已发布二进制消费最新 Depot 或 Wharf 钉住的 `PLUMB_CONFIGURATION`，不可读即拒绝。未绑定的开发与候选构建使用本地规则。
- 规则覆盖限调试构建和显式 `PLUMB_HOME`，所得证明不能向已发布二进制核验。
- 根章程保持七段、8192 字节与 100 行以内。存量上限仅由 document 原子持有，超标时两项均未越过存量上限才记 noted。
- 仓库多文件 Skill 入口最多 4096 字节，单篇引用最多 12288 字节。预算不扩大 Markdown 白名单，嵌套章程与禁用文档始终阻断。
- Ectropy、Sidecar、Runseal 各自拒绝内嵌与独立声明并存。Ectropy 缺省继承 Depot。

### 证明与交付

- `configuration install` 投影两枚提交钩子。Guard 状态落在 `PLUMB_HOME`，紧凑证明随 Git 历史保存。
- 落地与盖印须核验精确树、证明点名的生产者及现行 Depot 配置世代。基线或权威移动后续证，多权威用 `Authority::among` 选取。
- 稳定封印记录 producer，Wharf 跨作业钉住配置。遗留 depot 可读，省略时须成功解析浮动世代。
- 受管宿主源码仓推断 `guard/ectropy`，传递同一配置世代与 Depot 标记。纯 Simplex 工作区仅在显式声明时推断该检查。
- Guard 拥有租约、目标、注册表、前置与绑定。昂贵工作前检查前置，未变的 action world 不启动进程，恢复只重试受影响工作。
- 稳定包移动仅重试一次，控制位移动须报告。捕获不等于执行。
- Lock 绑定源、工具、展开与审查，拒绝过期、多余或未知证据。鉴权禁止进入仓库代码，离线禁止凭据。包进程按捕获的 Execution 绑定核验工具。
- `delivery` 内核与 Concord 共用 squash 合并和回读契约。调用方执行参数向量，回读成功后才按推送 head 租约删除分支，点名保留已移动引用。
- 仅源与基线均无 Plumb 治理时可接原生核验器。原生证据绑定输入，`confirm` 不证明结果，`revalidate` 重跑核验。CLI 不因缺证切换门禁。
- `follow` 仅观察自有 Auto Issue 与拉取请求，有界重试并保留已移动、非空或未知之物。

### 发布与 Depot

- `release` 仅在发布线头盖印，版本只升。一枚标记和一份封印覆盖全部可执行文件，`ship` 交 Wharf 出版。
- 下一枚标记前清偿发行、main 持有变更、changelog 与声明的 skill 寄存、关线义务。main 按内容包含判断，义务表中清偿与检测器须成对。
- 后继例外只认组织受保护 main 的决定，限立即后继与第一枚 RC。稳定晋升须核验已完成的精确 RC，后继完成即耗尽决定。
- 发行进度以 Wharf 的 `distribution.json` 为准。缺记录时按封印保守判断。已有公开物不得撤回，历史标记不授予今日生产能力。
- 构建复用按实际输入与工具世界判断，出版另绑标记与实现。身份变化不重做无关工作。
- Depot 世代不可变、可寻址。频道指针每次移动都须点名发布标记并条件回读。Scene 材料不授予执行许可。
- changelog 与产品 skill 经 `--dir` 从临时介质寄存，禁止占用仓库或工具 data home。产品 skill 只含一个至多 3072 字节的 SKILL.md，承诺不得超过已发布能力。

### Simplex

- 纯 Simplex 发布与 Cargo 互斥。受管工作区拒绝锁文件、模糊版本及 tools 席位，外部依赖限组织命名空间和 stable 频道。
- 根级工作区推断无凭据只读 Guard，绑定暂存树、稳定生产者、有效依赖印章和远端规格世界，依次检查格式、构建、运行已声明规格并清理临时目录。
- 依赖闭包每个 Lemma 只取一个坐标，同频道同 x.y 取最大补丁，拒绝不兼容坐标与超过 256 个节点的依赖图。反向验证按依赖顺序隔离执行。
- 盖印只比较候选与上一稳定树各自声明的发布 Lemma 的 API 与 ABI 指纹来核验 Y/Z 演进。
- 规格归 `[release.specs]`。按基线、已合入 overlay、数值升序的在途 Issue 叠加，跨单同路径拒绝。对象只创建，逐项复验摘要后可离线水合。
- 规格折叠时补丁禁止退役，Y/X 退役须审计。绑定新基线时原子清空在途项，重开 overlay 序列。

### 身份与证据

- Radicula 拥有配置级联与 derive。Plumb 从身份派生前缀，清单保留注入环境键原样。
- 一次 CLI 运行一次观测。仅 start 绑定父链，finish 带退出码。非零时只记首个静态故障码。
- 每个工具只保留一个 data home。机器状态点名版本，拒绝未知版本，邻位写入后整体替换。操作受管路径须同时有注册记录和路径内标记。
- 实例身份按参数、环境、配置、SSH 主机公钥取值。无效获胜层不回退，身份不授予权限。
- Brand 显式启用。Crest 拥有几何、调色与变体。构建证据不证明浏览器外观或运行时请求覆盖。
- Lane 确认须关联原未知、新公共授权引用与精确变更观测。消费者须自行从权威取回并核验新回执。
- Windtun 核验非稳定标记与实际档案，晋升始终为 false。语义门未在 open、stamp 或 ship 启用。
- 共享交付内核尚未声明布局座位。

## Non-goals

Wharf 独占 Depot 与发行记录写入。仓库不携带工作流副本或发行密钥。Seatrial 拥有 scene 执行，Ectropy 拥有 AST 与词汇法律，Concord 拥有普通 Issue 交付与 worktree 编排。

## Authorities

- 经裁决的源定义行为与架构。GitHub Issue 与拉取请求记录决定、范围与验收证据。
- `--help` 定义用法，`plumb cookbook` 提供按码寻址的恢复步骤。错误、状态与审计输出提供当前运行证据。
- Depot 产品 Skill 持有耐久入口与承诺，`release.skill = true` 声明受管交付。
- 本章程定义仓库交付约束。可判定规则进入规则集，配置细节紧邻配置键，有界工作归 Issue。
- `crates/cli/{rules,assets,cookbook,help}` 是受管资源。散文契约随资源携带，禁止内联进字面量。

## Verification

暂存预定树后运行 `ectropy .`，须打印 `clean`。运行 `cargo test --workspace` 和 `cargo build --bin plumb`，要求 `./target/debug/plumb doctor --locked .` 零发现。
分别运行 `runseal :liberte ./target/debug/plumb guard` 与 `runseal :liberte plumb guard`，核验候选和已安装权威下的暂存树。

## Exit

超出概念预算时拆分。主权重复或边界反复同步演化时融合。转移责任须一并转移权威与可重复核验。宿主吸收能力或过渡期满时退役。见[封域章程](https://github.com/PerishLab/.github/blob/main/governance/bailiwick.md#boundary-change)。
