# Plumb

开工与交付前阅读 [PerishLab 交付治理](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)；组织级 Issue、拉取请求与验收以它为准。

## Question

源与工具权威变化时，多代理会话如何让仓库结构、锁、Guard 证明与发布标记保持为真？Plumb 将同一可执行骨架带入各仓；实践定型后只留单一默认，产品仅声明身份与取值。

## Responsibility

Plumb 拥有仓库声明、Doctor 观测、Guard 暂存树证明、锁与不可变发布标记，携带规则、Cookbook 与资产，提供实例身份及 Brand、Windtun 静态检查。
本仓是骨架的活体标本：原型建成并发布才算标本，未行使契约须明示；先交付检查再交付生成器，保持各元素可拆除。

## Invariants

### 声明与规则

- 产品仅在 `plumb.toml` 的 `[identity] ns` 命名一次且等于仓库名。
- `[layout]` 声明座位与文件，Rust 成员在 `crates/*`；缺声明时 Doctor 记 blind，Guard 拒证。
- 运行时位置由 `plumb::seat` 解析，编译期非规则回退用 `plumb::seat::resource!` 携带。
- `catalog.toml` 定要求，`taxonomy.toml` 归档；`atoms/` 判断，`suites/` 只选择；停判规则退出目录。
- 已发布二进制消费最新 Depot 或 Wharf 钉住的 `PLUMB_CONFIGURATION`，不可读即拒绝；未绑定构建使用本地规则。
- 规则覆盖限调试构建与显式 `PLUMB_HOME`，所得证明不能向已发布二进制核验。
- 根章程保持七段、8192 字节与 100 行内；存量上限仅归 document 原子，两项均未越存量上限才记 noted。
- 仓库多文件 Skill 入口至多 4096 字节、单篇引用 12288 字节；不扩大白名单，嵌套章程与禁用文档始终阻断。
- Ectropy、Sidecar、Runseal 拒绝内嵌与独立声明并存；Ectropy 缺省继承 Depot。

### 证明与交付

- `configuration install` 投影双提交钩子；Guard 状态落于 `PLUMB_HOME`，紧凑证明随 Git 历史保存。
- 落地与盖印须核验精确树、生产者及现行配置世代；基线或权威移动后续证，多权威用 `Authority::among` 选取。
- 稳定封印记录 producer，Wharf 跨作业钉住配置；遗留 depot 可读，省略时须解析浮动世代。
- 受管源码仓推断 `guard/ectropy` 并传递同一配置世代；纯 Simplex 仓仅显式声明时推断。
- Guard 拥有租约、目标、注册表、前置与绑定；未变 action world 不起进程，恢复仅重试受影响项。
- 远端全强度 Guard 仅在仓库、生产者、配置世代、ci-latest 解析集、容器摘要与动作证明全等时复用默认分支权威 `guard-runtime` 非通配动作，严禁信任本地提交证明。
- 稳定包移动仅重试一次，控制位移动须报告；捕获不等于执行。
- Lock 策略绑定受管 Cargo 与策略输入，核验源、工具、展开与审查并拒过期或未知证据；鉴权禁入仓代码，离线禁凭据，包进程按 Execution 绑定工具。
- `delivery` 与 Concord 共用 squash 合并及回读契约；回读成功后按 head 租约删分支，保留已移动引用。
- 仅源与基线均无 Plumb 治理时可接原生核验器；`confirm` 不证结果，`revalidate` 重检，缺证不切门禁。
- `follow` 仅观察自有 Auto Issue 与拉取请求，有界重试并保留已移动、非空或未知项。

### 发布与 Depot

- `release` 仅在发布线头盖印且版本只升；`release preflight` 在隔离临时库与临时 `SIMPLEX_HOME` 零写入预检印章演进与规格折叠下界，并在 `specs fold --bind` 与 `release open` 前拦截越界版本；单标记与单封印覆盖全部可执行文件，交 `ship` 由 Wharf 出版。
- 下枚标记前清偿发行、main 持有、changelog 与声明 skill 寄存及关线义务；main 按内容包含判断，清偿与检测器须成对。
- 后继例外只认受保护 main 决定，限立即后继与首枚 RC；稳定晋升须核验已完成的精确 RC，完成即耗尽决定。
- 发行进度以 Wharf `distribution.json` 为准，缺记录按封印保守判断；公开物不撤回，历史标记不授今权。
- 构建复用按输入与工具世界判断，出版另绑标记与实现；身份变化不重做无关工作。
- Depot 世代不可变可寻址，频道指针移动须点名标记并条件回读；Scene 材料不授执行许可。
- changelog 与 skill 经 `--dir` 从临时介质寄存，禁占仓库或 data home；skill 仅含至多 3072 字节 `SKILL.md` 且承诺不越已发布能力；`skill --product` 跨席位管理第一方 Depot 技能并将他品账本隔离于 `state/skills/<product>.json`。

### Simplex

- 纯 Simplex 发布与 Cargo 互斥；拒绝锁文件、模糊版本与 tools 席位，外部依赖限组织命名空间与 stable 频道。
- 根工作区推断无凭据只读 Guard，绑定暂存树、生产者、依赖印章与规格世界，依次检查格式、构建、运行规格并清理临时目录。
- 依赖闭包每 Lemma 单坐标、同 x.y 取最大补丁，拒不兼容坐标与超 256 节点图；反向验证按拓扑隔离执行。
- 盖印仅比较候选与上一稳定树发布 Lemma 的 API/ABI 指纹以核验 Y/Z 演进。
- 规格归 `[release.specs]`，按基线、已合入 overlay 与升序在途 Issue 叠加，跨单同路径拒绝；对象只创建，离线复验摘要后水合，`cache transport` 仅传输经离线摘要复验的只读规格对象。
- 规格折叠时补丁禁退役，Y/X 退役须审计；绑定新基线时原子清空在途项并重开 overlay 序列。

### 身份与证据

- Radicula 拥有配置级联与 derive；Plumb 从身份派生前缀，清单保留注入环境键原样。
- 单次 CLI 运行单次观测：仅 start 绑父链，finish 带退出码，非零仅记首个静态故障码。
- 每工具单 data home；机器状态点名版本并邻位原子替换，操作受管路径须兼具注册记录与路径内标记。
- 实例身份按参数、环境、配置、SSH 主机公钥取值；无效获胜层不回退，身份不授权限。
- Brand 显式启用，Crest 拥有几何、调色与变体；构建证据不证浏览器外观或运行时覆盖。
- Lane 确认须关联原未知、新公共授权引用与精确观测，消费者须自行回读核验。
- Windtun 核验非稳定标记与档案，晋升恒为 false；语义门未在 open、stamp、ship 启用。
- 共享交付内核尚未声明布局座位。

## Non-goals

Wharf 独占 Depot 与发行记录写入；本仓不携工作流副本或发行密钥。Seatrial 拥有 scene 执行，Ectropy 拥有 AST 与词汇法律，Concord 拥有普通 Issue 交付与 worktree 编排。

## Authorities

- 经裁决源码定义行为与架构；GitHub Issue 与拉取请求记录决定、范围与验收证据。
- `--help` 定义用法，`plumb cookbook` 提供按码恢复步骤；错误、状态与审计输出提供运行证据。
- Depot 产品 Skill 持有耐久入口与承诺，`release.skill = true` 声明受管交付。
- 本章程定义仓库交付约束；可判定规则入规则集，配置细节邻配置键，有界工作归 Issue。
- `crates/cli/{rules,assets,cookbook,help}` 为受管资源，散文契约禁内联字面量。

## Verification

暂存预定树后运行 `ectropy .`（须打印 `clean`）、`cargo test --workspace` 与 `cargo build --bin plumb`，要求 `./target/debug/plumb doctor --locked .` 零发现。
分别运行 `runseal :liberte ./target/debug/plumb guard` 与 `runseal :liberte plumb guard`，核验候选与已安装权威下的暂存树。

## Exit

超出概念预算时拆分，主权重复或边界同步演化时融合；转移责任须同步转移权威与可重复核验，宿主吸收或过渡期满时退役。见[封域章程](https://github.com/PerishLab/.github/blob/main/governance/bailiwick.md#boundary-change)。
