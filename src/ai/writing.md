# 内容文件怎么写

`content` 文件夹里的 `.lulu` 文件合起来是一份内容，写在哪个文件都行。`//` 后面是注释。每个文件开头的注释说明了那一类怎么写，改之前先读。一句以 `;` 或 `}` 结尾。单位是米、度（角度）、公斤、℃、秒。x 往东，y 往北，z 往上。

## 顶层能写什么

| 写法 | 是什么 |
| --- | --- |
| `asset 英文名 "中文名" (参数 = 默认值, …) { … }` | 一件东西，由带材料的形体拼成 |
| `module 英文名(参数) { … }` | 拼东西用的一段，不能单独摆 |
| `function 名字(参数) = 算式;` | 一个算式 |
| `material 英文名 "中文名" { 字段 = 值; … }` | 一种材料，见 catalog 的 making |
| `reaction 英文名 "中文名" { 甲*几成 + 乙*几成 -> 丙*几成; at = ℃; heat = 千焦每公斤; rate = 快慢; }` | 规律推不出来的反应。左右按质量要相等，尽量不写，写材料的成分 |
| `land island { bound = …; brush = […]; grow = […]; }` | 地形，见下 |
| `scene island { … }` | 摆东西，见下。实验场是 `scene lab` 和 `land lab` |
| `place`、`npc`、`quest`、`animal`、`clip`、`chat`、`note`、`gear`、`chapter`、`experiment`、`feel` | `种类 英文名 "中文名" { 字段 = 值; … }`，能写哪些字段见 catalog 的 fields |

同名的 `land`、`scene` 可以在几个文件里接着写。同名的 `asset` 不行。

## 一件东西

材料名当前缀用，后面跟形体或者 `{ … }`。没有材料的形体会报错。前缀从外到里依次起作用。挨着的部件（三厘米以内）自动连在一起，悬空的会给出警告。底面放在 z = 0。

```
asset side_table "小桌" (w = 0.9, h = 0.7) {
  wood() translate([-w/2, -w/2, h - 0.05]) cube([w, w, 0.05]);
  wood() for (x = [-1, 1]) for (y = [-1, 1]) translate([x * (w/2 - 0.05), y * (w/2 - 0.05), 0]) cylinder(h = h - 0.05, r = 0.03);
  color([0.8, 0.2, 0.2]) iron() translate([0, 0, h]) sphere(r = 0.08);
}
```

形体：

- `cube([长x, 宽y, 高z], center = 0)`：不写 center 时从角上量起
- `sphere(r)`
- `cylinder(h, r, r1, r2, center = 0)`：立着的；r1、r2 是下、上两头的半径，锥子写 `r2 = 0`
- `tube(h, r, wall, staves, lid = 1)`、`pot(…)`：板条围成的桶；tube 默认有盖，pot 默认敞口。围好以后能装东西
- `ring(r, w, t, n)`：一圈箍。w 高，t 厚，n 几段
- `cord(from, to, r, len, hold)`、`drape(u, v, step, peg, r)`：绳子和布，两头碰到什么就系在什么上，见 catalog 的 making

前缀：

- `translate([x, y, z])`、`rotate(度)` 绕 z 轴、`rotate([绕x, 绕y, 绕z])`、`scale([x, y, z])`
- `color([红, 绿, 蓝])`：0 到 1
- `anchor()` 固定在地上，不会倒；`weld(k)` 连得结实几倍
- `heat(℃)` 一开始多热，`soaked(几成)` 一开始多湿
- `battery()` 电源，`lamp()` 通电会亮，`coil(turns)` 线圈
- `hinge(at, axis, min, max, powered)` 能转的门轴，`ball(at)` 万向节：后面的部件挂在前面的上面
- `union() { … }` 只是归在一起；`difference() { 第一个; 其余的… }` 从第一个里挖掉其余的。什么形状都能挖，斜着、套着、挖穿都行；切断了就是两件。碰撞、分量、碎法都跟着洞走。球比圆柱费，能用圆柱就用圆柱；挖出来的坑目前装不了水，装东西用 `pot`、`tube`

装东西，写在 `tube` 或 `pot` 后面：

```
asset small_cask "小酒桶" () {
  wood() tube(h = 0.5, r = 0.2, wall = 0.02, staves = 10);
  for (z = [0.1, 0.4]) translate([0, 0, z]) iron() ring(r = 0.205, w = 0.03);
  inside() fill(water, kg = 20);
}
```

`inside(open = true)` 是敞口的。同一个容器能连写几个 `fill` 混着装。`vent(r, aim)` 在容器上开一个口子，写在 `fill` 后面。

## 算式

`+ - * / %`，比较 `< > <= >= == !=`，`&& || !`，`条件 ? 甲 : 乙`，列表 `[1, 2, 3]`，范围 `[从:到]` 或 `[从:隔几:到]`（含两头），取第几个 `l[0]`。函数：`sin cos tan`（用度）`atan2 sqrt abs pow floor ceil round min max len rand(从, 到)`。`rand` 每一件都不一样，同一件每次都一样。

`for (i = [0:4]) …`、`if (条件) … else …`，变量 `w = 3;` 写在用它之前。

```
function half(x) = x / 2;
module leg(h) { wood() cylinder(h = h, r = 0.03); }
asset stool "凳子" (h = 0.4, n = 3) {
  for (i = [0:n - 1]) rotate(i * 360 / n) translate([0.14, 0, 0]) leg(h = h);
  wood() translate([0, 0, h]) cylinder(h = 0.04, r = half(0.44));
  if (n > 3) iron() translate([0, 0, h / 2]) ring(r = 0.15, w = 0.02);
}
```

## 摆到世界里

```
scene lab {
  at([20, 12]) crate();
  at([22, 12], rot = 30, z = 0.5) barrel_row();
  for (i = [0:2]) at([24 + i * 1.5, 12]) crate();
}
asset barrel_row "一排桶" () { for (i = [0:1]) translate([i * 0.8, 0, 0]) empty_barrel(); }
```

`at([东, 北], rot = 度, z = 离地高)` 后面跟一件资产，可以给参数。改了摆放，还没被动过的东西会原地换掉，动过的留着原样。

## 地形

`bound` 是能走动的范围的半边长。`brush` 从上往下一笔笔画，后面的盖着前面的；海面高 0，没有陆地的地方是海底。每一笔是一组：

- `["isle", 半径, 高, 东, 北]` 陆地的底子，不写位置就在正中
- `["hill", 东, 北, 半径, 高]` 加高；`["mount", …]` 有山脊沟壑的高山；`["dune", …]` 沙丘
- `["flat", 东, 北, 半径, 高]` 整平到这个高度
- `["lake", 东, 北, 半径, 水面高, 深]` 湖，自动垫出岸；把 `"lake"` 换成液体材料的名字就是那种液体的池子
- `["ridge", 半宽, 加高, x1, y1, x2, y2, …]` 沿折线的山脊；`["river", 半宽, 河底高, …点]`；`["cut", 半宽, 高, …点]` 切开一条窄道；`["path", 半宽, 0, …点]` 踩出来的路
- `["bare", 东, 北, 半径]` 不长草；`["glade", 东, 北, 半径]` 不长树；`["woods", 东, 北, 半径, 0 到 1]` 树多密；`["arid", 东, 北, 半径, 0 到 1]` 干裂
- `["snow"、"desert"、"ash"、"swamp", 东, 北, 半径]` 地貌
- `["gale", 东, 北, 半径, 每秒几米, 往哪吹]` 常年的风，0 往东、90 往北、180 往西

`grow` 是自己长出来的：`["资产", "地貌", 每百平方米几株, 最低, 最高, 最陡, 成片几成]`，地貌写 `""` 是普通地方。

## 一种新东西的完整例子

写成分和几样性质，怎么化、怎么烧、怎么碎、能不能吃都由规律推出来。

```
material jelly "果冻" {
  color = [0.85, 0.25, 0.35]; density = 1100; tough = 80; hard = 0.01;
  water = 0.80; sugar = 0.17; protein = 0.03; melt = 40;
}
asset jelly_cube "果冻块" () { jelly() translate([-0.15, -0.15, 0]) cube([0.3, 0.3, 0.3]); }
```
