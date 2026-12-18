# FIRE

| hash | name | signature | status | notes |
|---|---|---|---|---|
| C5985661AC45DA60 | ADD_EXPLOSION_WITH_USER_VFX | void ADD_EXPLOSION_WITH_USER_VFX(Vector3 p0, int p1, int p2, float p3, int p4, bool p5, float p6) | db | title+0x3c048a0 |
| 6256DACF8290A709 | ADD_EXPLOSION | void ADD_EXPLOSION(Vector3 p0, int p1, float p2, bool p3, bool p4, float p5) | untested | Finding from SixMP's research (Kane & Kai, CC BY 4.0): thrown-weapons.md. Reported tags in build 1.0.2.1: 0 grenade, 1 sticky bomb, 2 molotov, 53 flashbang. Not locally verified; there is no confirmed damage-free replay mode. |
| 9B2B2FE927B56E85 | ADD_OWNED_EXPLOSION | void ADD_OWNED_EXPLOSION(Vector3 p0, Vector3 p1, int p2, float p3, int p4, int p5, float p6) | db | title+0x3c04bb0 |
| EB4BDA9D2F48B992 |  | slots `f f f` -> `-` |  | title+0x3c04c40 |
| 56DA22EEE710CD38 |  | slots `v v f f f f` -> `-` |  | title+0x3c04ca0 |
| 1901FB8088931194 |  | slots `v v f f f` -> `q` |  | title+0x3c04d30 |
| F64ADA162607BAAB |  | slots `i v f f f f f f f v f i i` -> `q` |  | title+0x3c04dd0 |
| 89076BDD80270C41 |  | slots `i v f f f f f f f v f f i i i` -> `q` |  | title+0x3c04ef0 |
| 4867B623E50FD1C3 |  | slots `v f` -> `-` |  | title+0x3c05040 |
| 2193BF6A96393F03 |  | slots `i i i` -> `-` |  | title+0x3c050a0 |
| 581750061E0C2116 |  | slots `i i` -> `-` |  | title+0x3c050f0 |
| 22FB932ECB86D078 |  | slots `i i` -> `-` |  | title+0x3c05140 |
| 80BB7D9E49B9049A | GET_CLOSEST_FIRE_POS | bool GET_CLOSEST_FIRE_POS(Any p0, Vector3 p1) | db | title+0x3c08f80 |
| 0519E1F7069E8439 | GET_NUMBER_OF_FIRES_IN_RANGE | int GET_NUMBER_OF_FIRES_IN_RANGE(Vector3 p0, float p1) | db | title+0x3c0bc20 |
| 2308366D5BBABA6D | _IS_ENTITY_BEING_DAMAGED_BY_FIRE | bool _IS_ENTITY_BEING_DAMAGED_BY_FIRE(Entity p0) | db | title+0x3c0dcf0 |
| 3F29A69C323DACAA | _IS_ENTITY_CONSUMED_BY_FIRE | bool _IS_ENTITY_CONSUMED_BY_FIRE(Entity p0) | db | title+0x3c0dd50 |
| 31DA83C1E4283C8E | IS_ENTITY_ON_FIRE | bool IS_ENTITY_ON_FIRE(Vector3 p0) | db | title+0x3c0e2c0 |
| 4005500F26917D51 | IS_EXPLOSION_ACTIVE_IN_AREA | bool IS_EXPLOSION_ACTIVE_IN_AREA(int p0, Vector3 p1, Vector3 p2) | db | title+0x3c0e890 |
| EC5DA52C7C6E45BC | IS_EXPLOSION_IN_AREA | bool IS_EXPLOSION_IN_AREA(int p0, Vector3 p1, Vector3 p2) | db | title+0x3c0e900 |
| 49C2A82A199DB28E |  | slots `i i` -> `q` |  | title+0x3c0e970 |
| 27D3446F29D227B9 | IS_EXPLOSION_IN_SPHERE | bool IS_EXPLOSION_IN_SPHERE(int p0, Vector3 p1, float p2) | db | title+0x3c0e9d0 |
| 3036EF851DB7DD5B | _IS_EXPLOSION_IN_VOLUME | bool _IS_EXPLOSION_IN_VOLUME(int p0, int p1) | db | title+0x3c0ea40 |
| 59C5FD2519E6ADD4 |  | slots `i i` -> `q` |  | title+0x3c0eaa0 |
| 051A91985E653B3A |  | slots `i i` -> `q` |  | title+0x3c0eb00 |
| 16EB5DC7B31C08F6 |  | slots `-` -> `q` |  | title+0x3c0eb60 |
| D336C4798690C1D2 |  | slots `v i` -> `q` |  | title+0x3c0ebb0 |
| 81CFD7C096D67A69 |  | slots `i` -> `q` |  | title+0x3c0ec10 |
| FB1B5082EDF64AA7 |  | slots `i` -> `q` |  | title+0x3c0ec70 |
| 9F09554B2B2A8CCD |  | slots `-` -> `q` |  | title+0x3c0ecd0 |
| 5BB297DD3B238BE7 | START_ENTITY_FIRE | void START_ENTITY_FIRE(Entity p0, float p1, int p2, int p3) | db | title+0x3c16d70 |
| FBAFC777947C9E81 | START_SCRIPT_FIRE | int START_SCRIPT_FIRE(Vector3 p0, float p1, Any p2, float p3, int p4) | db | title+0x3c170a0 |
| 08FF8E6019BAF963 |  | slots `f` -> `-` |  | title+0x3c17130 |
| 4099BB3CF947ADCE |  | slots `q` -> `-` |  | title+0x3c17180 |
| 9608BA7361EBD265 |  | slots `i` -> `q` |  | title+0x3c171d0 |
| FBD63755D7BFF6D3 |  | slots `-` -> `q` |  | title+0x3c17230 |
| 3A44BF3B9E8247F2 |  | slots `i i` -> `q` |  | title+0x3c17280 |
| 3BF3E1677C6F8AE2 | STOP_ENTITY_FIRE | void STOP_ENTITY_FIRE(Entity p0, bool p1, bool p2) | db | title+0x3c17470 |
| 42BDE8F724C70DB8 | STOP_FIRE_IN_RANGE | void STOP_FIRE_IN_RANGE(Vector3 p0, float p1) | db | title+0x3c174e0 |
