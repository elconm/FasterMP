# PLAYER

| hash | name | signature | status | notes |
|---|---|---|---|---|
| C4007492FEC69C85 | GET_DISCOVERABLE_NAME_HASH_AND_TYPE_FOR_ENTITY | int GET_DISCOVERABLE_NAME_HASH_AND_TYPE_FOR_ENTITY(Entity p0, Any p1) | db | title+0x3c09590 |
| DC3E99DC717BEE65 | _GET_CONSTRUCTED_DISCOVERED_CHARACTER_NAME | int _GET_CONSTRUCTED_DISCOVERED_CHARACTER_NAME(Any p0, int p1, int p2) | db | title+0x3c095f0 |
| DA2DD28D9463378A |  | slots `q` -> `q` |  | title+0x3c09650 |
| 6D738559B1B46693 | CLEAR_PLAYER_WANTED_LEVEL | void CLEAR_PLAYER_WANTED_LEVEL(Entity p0) | db | title+0x3e83400 |
| 1D4867B52FB3052E | GET_MAX_WANTED_LEVEL | int GET_MAX_WANTED_LEVEL() | db | title+0x3e86760 |
| 708270F8E4E5C4CA | GET_WANTED_LEVEL_THRESHOLD | int GET_WANTED_LEVEL_THRESHOLD(int p0) | db | title+0x3e88540 |
| F6740262543ACD06 | GET_PLAYER_WANTED_LEVEL | int GET_PLAYER_WANTED_LEVEL(Entity p0) | db | title+0x3e885a0 |
| 9C3A7C8B37E7C516 | IS_PLAYER_BEING_ARRESTED | bool IS_PLAYER_BEING_ARRESTED(Ped ped, bool p1) | untested | title+0x3e8bb00 (catalog slots q q i -> q, real handler). Community DB name; takes the 128-bit player ped guid (two slots) and a flag (world::being_arrested passes false). Not yet live-tested. |
| DBCDB3C91E3F52B3 | IS_PLAYER_WANTED_LEVEL_GREATER | bool IS_PLAYER_WANTED_LEVEL_GREATER(Entity p0, int p1) | db | title+0x3e8c860 |
| 9E97248D209BAC99 |  | slots `-` -> `q` |  | title+0x3e8c8e0 |
| 05963394343308C0 | REPORT_POLICE_SPOTTED_PLAYER | void REPORT_POLICE_SPOTTED_PLAYER(Entity p0, int p1) | db | title+0x3e8f3c0 |
| 5F1FCCF0AE7A57DB |  | slots `i` -> `q` |  | title+0x3e8f440 |
| F3C87E2F9F2FF6B1 |  | slots `-` -> `i` |  | title+0x3e8f4a0 |
| 3917CCB414B4228D |  | slots `b i i i q i` -> `q` |  | title+0x3e8f500 |
| AAB1DA038E5C18C0 |  | slots `v i i q i` -> `q` |  | title+0x3e8f570 |
| F5232E6708E87849 |  | slots `q i q i` -> `q` |  | title+0x3e8f5e0 |
| 0D705C30D6E46F42 |  | slots `v i q i` -> `q` |  | title+0x3e8f640 |
| AC4EF8F92E5C040C |  | slots `b i i q i` -> `q` |  | title+0x3e8f6b0 |
| 9E4F889A82485E21 |  | slots `i q i` -> `q` |  | title+0x3e8f720 |
| F2713A2FA9ED06EC |  | slots `i` -> `q` |  | title+0x3e8f780 |
| 40EE23F48CCDCC65 |  | slots `v v i q q i i` -> `q` |  | title+0x3e8f7f0 |
| B97DFBC724BFCF47 |  | slots `i` -> `-` |  | title+0x3e8f8b0 |
| 3CE0E8AFED6E86CE | RESET_PLAYER_ARREST_STATE | void RESET_PLAYER_ARREST_STATE(Ped ped) | untested | title+0x3e8f900 (catalog slots q q -> void, real handler). Community DB name; takes the 128-bit player ped guid (two slots). Used by world::reset_arrest_state; not yet live-tested. |
| 5BAF165C48306867 |  | slots `-` -> `-` |  | title+0x3e8f970 |
| D887F29B1E4B71CB |  | slots `-` -> `-` |  | title+0x3e8f9b0 |
| 3A33291F0FB70F9A |  | slots `-` -> `-` |  | title+0x3e8f9f0 |
| 1BEBB141206D576B |  | slots `i i` -> `-` |  | title+0x3e8fa30 |
| 4A36708A59FA5270 |  | slots `i q` -> `-` |  | title+0x3e8fa80 |
| E682DACD61620579 |  | slots `-` -> `-` |  | title+0x3e8fad0 |
| A70D7ED4A603BE28 |  | slots `i i q` -> `q` |  | title+0x3e8fb10 |
| E6A54FA37EBEEFF1 |  | slots `i i` -> `q` |  | title+0x3e8fb70 |
| 7174F351F9D2EB0E | RESET_WANTED_LEVEL_DIFFICULTY | void RESET_WANTED_LEVEL_DIFFICULTY(Entity p0) | db | title+0x3e8fbd0 |
| 06E9466BDBC31217 |  | slots `-` -> `-` | stub | title+0x3e8fc40 |
| 18BF4B8DCC2DA693 |  | slots `v i q` -> `q` |  | title+0x3e8fc80 |
| 5DC1B8E8C7FA6938 |  | slots `i` -> `-` |  | title+0x3e8fcf0 |
| 8192C08DE98AD255 | SET_ALL_NEUTRAL_RANDOM_PEDS_FLEE_THIS_FRAME | void SET_ALL_NEUTRAL_RANDOM_PEDS_FLEE_THIS_FRAME(Entity p0) | db | title+0x3e8fe80 |
| C1633965659D7DBA |  | slots `q q i` -> `-` |  | title+0x3e8fef0 |
| DBAEABF8D0727603 |  | slots `i` -> `-` |  | title+0x3e8ff70 |
| CC94A82A03884C23 |  | slots `q q i` -> `-` |  | title+0x3e8ffc0 |
| D0E214F52A3E6759 | SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME | void SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME(Entity p0) | db | title+0x3e90040 |
| A60F156AFF14261A |  | slots `i i` -> `-` |  | title+0x3e900b0 |
| E34DDDDEB5DCE9F9 |  | slots `v i` -> `-` |  | title+0x3e90100 |
| 4EF83194F9141FBD |  | slots `q i i i` -> `-` |  | title+0x3e90160 |
| 3F4D07D3293F5738 |  | slots `q q i` -> `-` |  | title+0x3e901c0 |
| 62D6FDFEA82F839E |  | slots `i` -> `-` |  | title+0x3e90240 |
| 8A31B74018B9ED44 |  | slots `i i` -> `-` |  | title+0x3e90290 |
| C62EB7180D2D9B96 |  | slots `i i` -> `-` |  | title+0x3e902e0 |
| 4095C5D4D9C37B64 |  | slots `i f` -> `-` |  | title+0x3e90330 |
| C728BBA9810D5D01 |  | slots `i i i i` -> `-` |  | title+0x3e90380 |
| C564DBE7301F124C |  | slots `i i q` -> `q` |  | title+0x3e903e0 |
| 7042B9CCAD69C9EC |  | slots `i i` -> `-` |  | title+0x3e90440 |
| 76DA47ADCB9CF589 | SET_EVERYONE_IGNORE_PLAYER | void SET_EVERYONE_IGNORE_PLAYER(Entity p0, int p1) | db | title+0x3e90490 |
| FC2FB742A0E6A6F3 |  | slots `b i` -> `-` |  | title+0x3e90510 |
| 8A9EF83DB9739893 |  | slots `q q i` -> `-` |  | title+0x3e90560 |
| 080FFE81EDA3499E |  | slots `b i` -> `-` |  | title+0x3e905e0 |
| D41C3E867A5D4652 |  | slots `i` -> `-` |  | title+0x3e90630 |
| A222228308F4B874 |  | slots `v i` -> `-` |  | title+0x3e90680 |
| 11DC91E6D75B42D3 | SET_MAX_WANTED_LEVEL | void SET_MAX_WANTED_LEVEL(int p0) | db | title+0x3e90b70 |
| EA51341D15921F32 | _SET_MAX_WANTED_LEVEL_2 | void _SET_MAX_WANTED_LEVEL_2(int p0) | db | title+0x3e90bc0 |
| 1DE2344762D1AE35 |  | slots `v i` -> `-` |  | title+0x3e90c10 |
| D7E57470B7F6F964 |  | slots `i i` -> `-` |  | title+0x3e90c70 |
| C6E004E4798B2EC7 | _SET_DISABLE_PLAYER_WANTED_LEVEL | void _SET_DISABLE_PLAYER_WANTED_LEVEL(Ped ped, int disable) | untested | title+0x3e91860 (catalog slots q q i -> void, real handler). Community DB name; takes the 128-bit player ped guid (two slots) and an int flag (1 to disable, 0 to restore). Called alongside SET_POLICE_IGNORE_PLAYER in wanted.rs and combat.rs; not independently live-tested. |
| B6D3463D3684A7C8 |  | slots `q q i` -> `-` |  | title+0x3e918e0 |
| F7A9FC33FE08B0FA |  | slots `i i` -> `-` |  | title+0x3e91960 |
| C359E06DA2A87B62 |  | slots `i i` -> `-` |  | title+0x3e919b0 |
| C2F0F59F0FE34DE2 |  | slots `i i` -> `-` |  | title+0x3e91a00 |
| FF6F18C5F9E9CDA0 |  | slots `i` -> `-` |  | title+0x3e91a50 |
| 058300C864B3A9B4 |  | slots `i f i` -> `-` |  | title+0x3e91aa0 |
| 21BDB85D84375015 |  | slots `i i` -> `-` |  | title+0x3e91b00 |
| 895CEAF912BFC7FF | SET_PLAYER_MODEL | void SET_PLAYER_MODEL(bool p0, Any p1, bool p2) | db | title+0x44fcdc0 |
| A0A1CFBB9A79C349 |  | slots `i i i i q i` -> `q` |  | title+0x44fce20 |
| 0AB768C90340657C |  | slots `b v i i i` -> `q` |  | title+0x44fcea0 |
| 70FC2BB90F213B00 |  | slots `i` -> `-` |  | title+0x44fcf20 |
| 7AF79158288C46A1 |  | slots `i` -> `-` |  | title+0x44fcf70 |
| F4FB321CE3D5FBE7 |  | slots `-` -> `-` |  | title+0x44fcfc0 |
| 1AA6FC204BED798C |  | slots `-` -> `-` |  | title+0x44fd000 |
| 110A18B434463D0D |  | slots `i` -> `-` |  | title+0x44fd040 |
| AA022C2DAAC91D0E |  | slots `-` -> `-` |  | title+0x44fd090 |
| 1C8DAE92414C774E |  | slots `v` -> `-` |  | title+0x44fd0d0 |
| E79FE3E332369F3B |  | slots `i` -> `-` |  | title+0x44fd130 |
| 485EF7B40D5F9D9C |  | slots `i` -> `-` |  | title+0x44fd180 |
| 39D4C7A1A4BE6172 |  | slots `b` -> `-` |  | title+0x44fd1d0 |
| B9A521A73F697B8F |  | slots `i` -> `-` |  | title+0x44fd220 |
| EB7B262E17C63AED |  | slots `i` -> `-` |  | title+0x44fd270 |
| F93FE5615A3D1926 |  | slots `i` -> `-` |  | title+0x44fd2c0 |
| 6AF9F7BD3763C8DE |  | slots `i` -> `-` |  | title+0x44fd310 |
| D918A29DFF970F1C |  | slots `i` -> `-` |  | title+0x44fd360 |
| E395CAB147DE2867 |  | slots `i` -> `-` |  | title+0x44fd3b0 |
| FD4934121AAD0D2C |  | slots `i` -> `-` |  | title+0x44fd400 |
| 9D88EF5E0845B08C |  | slots `i` -> `-` |  | title+0x44fd450 |
| BF64780B15DB456B |  | slots `i` -> `-` |  | title+0x44fd4a0 |
| 9DBF793AA7A8D112 |  | slots `i v` -> `-` |  | title+0x44fd4f0 |
| A3F8F2105652CAD0 |  | slots `i v` -> `-` |  | title+0x44fd550 |
| CC6B9B7C4603EBF7 |  | slots `-` -> `-` |  | title+0x44fd5b0 |
| 2B3D885A120B181C |  | slots `-` -> `-` |  | title+0x44fd5f0 |
| 7BAA80094083D246 |  | slots `i i` -> `-` |  | title+0x44fd630 |
| CCFB5B184D9361EA |  | slots `i i i` -> `-` |  | title+0x44fd680 |
| 7AB3709D6F72B48D |  | slots `b` -> `-` |  | title+0x44fd6d0 |
| A029F63007796864 |  | slots `b i` -> `-` |  | title+0x44fd720 |
| A0AE833CB17398C0 |  | slots `b` -> `-` |  | title+0x44fd770 |
| EE562930C77C6B6D |  | slots `-` -> `-` |  | title+0x44fd7c0 |
| 415CCE4D7FD22084 |  | slots `-` -> `-` |  | title+0x44fd800 |
| 1801667A89FC9FD1 |  | slots `-` -> `-` |  | title+0x44fd840 |
| FCD4AB663A57F260 |  | slots `-` -> `-` |  | title+0x44fd880 |
| 9873BFAF9451F639 |  | slots `i i i` -> `-` |  | title+0x44fd8c0 |
| D4FAA52DC6CF1944 |  | slots `i i` -> `-` |  | title+0x44fd910 |
| 8C2CE1A84EECE381 |  | slots `i` -> `-` |  | title+0x44fd960 |
| 8362737567DEB4D1 |  | slots `b` -> `-` |  | title+0x44fd9b0 |
| C1414CDE12049AED |  | slots `i i` -> `-` |  | title+0x44fda00 |
| 1F402CF6851761F3 |  | slots `b v i q q v v i f` -> `-` |  | title+0x44fda50 |
| 1C4C804DE367770C |  | slots `b v i q q i v v i f v` -> `-` |  | title+0x44fdbd0 |
| B7A6FCE3C95BF442 |  | slots `b v i q q v v i f` -> `-` |  | title+0x44fdd70 |
| 53B7109E57A7520A |  | slots `b v i q q i v v i f v` -> `-` |  | title+0x44fdef0 |
| B2320252A44A6C95 |  | slots `b v i v v i f` -> `-` |  | title+0x44fe090 |
| 1D5E427E8092F3F2 |  | slots `b v i v v i` -> `-` |  | title+0x44fe130 |
| 901C13EBF2873B42 |  | slots `-` -> `-` |  | title+0x44fe1c0 |
| 2A060376D68F6D60 | DISABLE_PLAYER_FIRING | void DISABLE_PLAYER_FIRING(Any p0, Any p1) | db | title+0x44fe3d0 |
| BDA0EE0E3985B6EF | _DISABLE_PLAYER_INTERACTIVE_FOCUS_PRESET | void _DISABLE_PLAYER_INTERACTIVE_FOCUS_PRESET(bool p0, int p1) | db | title+0x44fe410 |
| E46A622DC81984BA |  | slots `v` -> `q` |  | title+0x44fe460 |
| 59E344EF18B41429 |  | slots `v` -> `q` |  | title+0x44fe4c0 |
| 2C9322C3CB89E22B |  | slots `-` -> `q` |  | title+0x44fe520 |
| CDF221B2A7A3610B |  | slots `-` -> `q` |  | title+0x44fe570 |
| 9552894B7CC68A7F |  | slots `i` -> `q` |  | title+0x44fe5c0 |
| BEF170AE2373F20A |  | slots `i i` -> `-` |  | title+0x44fe620 |
| 17B625E9A259AFF0 | SET_AIR_DRAG_MULTIPLIER_FOR_PLAYERS_VEHICLE | void SET_AIR_DRAG_MULTIPLIER_FOR_PLAYERS_VEHICLE(bool p0, float p1) | db | title+0x44fec10 |
| A5DA8EB6B033F543 |  | slots `i` -> `-` |  | title+0x44fec60 |
| BDC33D7F6BA9DD3A |  | slots `i i` -> `-` |  | title+0x44fecb0 |
| F47CF152597E83EE | GET_ENTITY_PLAYER_IS_FREE_AIMING_AT | bool GET_ENTITY_PLAYER_IS_FREE_AIMING_AT(bool p0, Any p1) | db | title+0x44ff1e0 |
| 2BFC148BF0492F25 |  | slots `i i i` -> `v` |  | title+0x44ff240 |
| 2785B3FB4295D0FA |  | slots `i i i` -> `v` |  | title+0x44ff2b0 |
| 85AE99BD03132B2C |  | slots `i i i` -> `v` |  | title+0x44ff320 |
| 2C9486A292777E21 |  | slots `i i i` -> `v` |  | title+0x44ff390 |
| D708C40729D70744 |  | slots `i i i` -> `v` |  | title+0x44ff400 |
| 655434928AD8173A |  | slots `-` -> `q` |  | title+0x44ff470 |
| 924D50736A78FDA3 |  | slots `i i` -> `v` |  | title+0x44ff4c0 |
| 7EE9354ECFC00A3E |  | slots `i i` -> `v` |  | title+0x44ff530 |
| 81117D3AD6C08F2B |  | slots `i i` -> `v` |  | title+0x44ff5a0 |
| 0CA73D1CBCB7EB67 |  | slots `i i` -> `v` |  | title+0x44ff610 |
| 094D350D658FC9FF |  | slots `i i` -> `v` |  | title+0x44ff680 |
| D55730B001DAFE90 |  | slots `-` -> `q` |  | title+0x44ff6f0 |
| BBCAC00C33D6CC3C |  | slots `i` -> `q` |  | title+0x44ff740 |
| 84F88E65F88D0782 | _GET_HAS_PLAYER_DISCOVERED_CHARACTER_NAME_SP | bool _GET_HAS_PLAYER_DISCOVERED_CHARACTER_NAME_SP(bool p0, int p1, int p2) | db | title+0x44ff7a0 |
| D77E69A98E3441C5 |  | slots `b q q` -> `q` |  | title+0x44ff800 |
| 17E941E849DD4541 |  | slots `b q q` -> `q` |  | title+0x44ff880 |
| 5592CCAF054A92DA |  | slots `b q q` -> `q` |  | title+0x44ff900 |
| A76AA64F6CC38FB0 |  | slots `b i i` -> `q` |  | title+0x44ff980 |
| A7C0B864E78AE16B |  | slots `i i` -> `q` |  | title+0x44ff9e0 |
| ECFE09382F8125E7 |  | slots `-` -> `q` |  | title+0x44ffa40 |
| 9914C97A3B571487 |  | slots `-` -> `q` |  | title+0x44ffaa0 |
| 9021C1961FBF4B10 |  | slots `-` -> `q` |  | title+0x44ffb00 |
| 7B0EB0FC814EBD45 |  | slots `-` -> `q` |  | title+0x44ffb50 |
| 78981250A8645F75 |  | slots `i` -> `f` |  | title+0x44ffba0 |
| 70F28D9770A7C5A7 |  | slots `v` -> `q` |  | title+0x44ffc00 |
| D23AE8BF4D6DF467 |  | slots `i q` -> `q` |  | title+0x44ffc60 |
| 53D9A003883D029E |  | slots `i` -> `q` |  | title+0x44ffcc0 |
| DFE5F354C7FB0E05 |  | slots `i` -> `q` |  | title+0x44ffd20 |
| AD3F87AD7F34AACB |  | slots `i` -> `q` |  | title+0x44ffd80 |
| C1E644041A135A95 |  | slots `i` -> `q` |  | title+0x44ffde0 |
| E3CE3A8A20411C7B |  | slots `b` -> `q` |  | title+0x44ffe40 |
| BD8101C828AA9FE6 |  | slots `b q` -> `q` |  | title+0x44ffea0 |
| CDAED99FBCB2B2F2 |  | slots `v i` -> `f` |  | title+0x44fff00 |
| 1E2C169EA3892D5A |  | slots `v i` -> `q` |  | title+0x44fff70 |
| 3531BD2E5850AD1F |  | slots `-` -> `q` |  | title+0x44fffd0 |
| 0C1B0CE52D9F9DE1 |  | slots `i` -> `f` |  | title+0x4500030 |
| B2CAE6886EA68034 |  | slots `i` -> `f` |  | title+0x4500090 |
| E8F471CCECC1DDA3 |  | slots `i` -> `v` |  | title+0x45000f0 |
| 5C24185C34EB3087 |  | slots `-` -> `q` |  | title+0x4500150 |
| 67EC1C807B7699DB |  | slots `i` -> `f` |  | title+0x45001a0 |
| C9FF06A12F33D1D1 |  | slots `i` -> `q` |  | title+0x4500200 |
| 37BAD22ED3EDE178 |  | slots `i` -> `v` |  | title+0x4500260 |
| 93E605BB2CA1AE3F |  | slots `-` -> `q` |  | title+0x45002c0 |
| 7ED12AA35AEFA0C9 |  | slots `b` -> `q` |  | title+0x4500310 |
| 97A19F4DC914609B |  | slots `b` -> `q` |  | title+0x4500370 |
| F4B208C4B724634B |  | slots `b` -> `f` |  | title+0x45003d0 |
| FBA93D8672D24441 |  | slots `b` -> `q` |  | title+0x4500430 |
| 8869149D210074DD |  | slots `b` -> `q` |  | title+0x45004a0 |
| A5D62948F380AB65 |  | slots `i` -> `q` |  | title+0x4500510 |
| 56FE0B2B53CD3EE7 |  | slots `i` -> `q` |  | title+0x4500570 |
| 9C19A5E2E977D6C3 |  | slots `i` -> `q` |  | title+0x45005d0 |
| 1B7E4CAC5E23FB0F |  | slots `i` -> `f` |  | title+0x4500630 |
| 5EB85DCA9490F214 |  | slots `-` -> `f` |  | title+0x4500690 |
| CE7040474F13BC24 |  | slots `-` -> `q` |  | title+0x45006f0 |
| 9385820775FF5704 |  | slots `i i` -> `q` |  | title+0x4500740 |
| E0746C9CC3C338A1 |  | slots `i i` -> `q` |  | title+0x45007a0 |
| 11B15EEA1371A386 |  | slots `i` -> `v` |  | title+0x4500800 |
| 62AEE2205EAFFC15 |  | slots `i` -> `q` |  | title+0x4500860 |
| 13EB5E998516C3BA | _GET_PLAYER_FREE_AIM_CLOSEST_ENTITY | bool _GET_PLAYER_FREE_AIM_CLOSEST_ENTITY(bool p0, Any p1) | db | title+0x45012c0 |
| 26A8372BB81C7A4F | GET_PLAYER_INDEX | Any GET_PLAYER_INDEX() | stub | title+0x4501320 |
| 3CD0DB1EC11E0857 | GET_PLAYER_INTERACTION_TARGET_ENTITY | bool GET_PLAYER_INTERACTION_TARGET_ENTITY(bool p0, Any p1, bool p2, bool p3) | db | title+0x4501370 |
| 2DFE46C8D8A0DAA1 | GET_PLAYER_PED | Ped GET_PLAYER_PED(bool p0) | db | title+0x45013e0 |
| CB46515410D66217 |  | slots `q q i` -> `f` |  | title+0x4501440 |
| 6637598F5199C222 | GET_PLAYER_TARGET_ENTITY | bool GET_PLAYER_TARGET_ENTITY(bool p0, Any p1) | db | title+0x45014d0 |
| F4F4E615D069188D | GET_PLAYERS_LAST_VEHICLE | Vehicle GET_PLAYERS_LAST_VEHICLE() | db | title+0x4501530 |
| 57CE93EFA49B9295 |  | slots `i i` -> `q` |  | title+0x4501590 |
| CAD84A37FF790367 |  | slots `q q` -> `-` |  | title+0x45015f0 |
| 4433B5071F5FDAB2 |  | slots `i` -> `q` |  | title+0x4501640 |
| E8EB16D7A1645CA2 |  | slots `-` -> `q` |  | title+0x45016a0 |
| EF7E0783BE5A240B |  | slots `i` -> `f` |  | title+0x45016f0 |
| 4A845CCF34305926 |  | slots `i` -> `f` |  | title+0x4501750 |
| 3BD829C2732F126A |  | slots `i` -> `q` |  | title+0x45017b0 |
| 079CC8ACD422F8FD |  | slots `-` -> `q` |  | title+0x4501810 |
| 1042FF45EADB37E1 |  | slots `-` -> `q` |  | title+0x4501860 |
| 90E741FD01D39097 |  | slots `-` -> `f` |  | title+0x45018b0 |
| EA6D2F94BF0EA4A4 |  | slots `i` -> `q` |  | title+0x4501910 |
| C1C129DDC33173A2 |  | slots `i` -> `q` |  | title+0x4501970 |
| 96151F28F799DF19 |  | slots `i i` -> `q` |  | title+0x45019d0 |
| 7BD20023EF9828A2 |  | slots `i i i` -> `v` |  | title+0x4501a30 |
| 310E70095B7F69CA |  | slots `i i` -> `v` |  | title+0x4501aa0 |
| AFEFEECB03608D2A |  | slots `i i` -> `v` |  | title+0x4501b10 |
| 4F82B1292711B1BA |  | slots `i i` -> `v` |  | title+0x4501b80 |
| 1686F04F5757B0FB |  | slots `-` -> `q` |  | title+0x4501bf0 |
| 77F6F7E56E58787C |  | slots `-` -> `q` |  | title+0x4501c50 |
| 5E217FC139B197E3 |  | slots `i q` -> `-` |  | title+0x4501ca0 |
| DAE6089FC1D93D22 |  | slots `i` -> `q` |  | title+0x4501cf0 |
| 31E7474CF5A25DAC |  | slots `i` -> `f` |  | title+0x4501d50 |
| FCF65A8A1F781AF0 |  | slots `i` -> `f` |  | title+0x4501db0 |
| 5C2CB31B3FF34ADB |  | slots `-` -> `v` |  | title+0x4501e10 |
| CE0179A02562841D |  | slots `q i i` -> `q` |  | title+0x4501e70 |
| 3667B44F0B027E92 |  | slots `v i` -> `f` |  | title+0x4501ed0 |
| D17899AA468EB30F |  | slots `-` -> `v` |  | title+0x4501f40 |
| 8E7E5529D775CC9F |  | slots `i` -> `q` |  | title+0x4501fa0 |
| 6FD083FFCF8D1155 |  | slots `i` -> `q` |  | title+0x4502000 |
| DBC5FD94E329B1B7 |  | slots `i` -> `f` |  | title+0x4502060 |
| 54EB353FB695866D |  | slots `v` -> `f` |  | title+0x45020c0 |
| C8DE3428BE5FEAE4 |  | slots `-` -> `q` |  | title+0x4502130 |
| 2914A92283CD0C67 |  | slots `b` -> `q` |  | title+0x4502180 |
| 7BEA0023BBB4007C |  | slots `b` -> `q` |  | title+0x45021e0 |
| 67F00F0822E9711A |  | slots `b` -> `q` |  | title+0x4502240 |
| A165B007F6008060 |  | slots `b` -> `q` |  | title+0x45022a0 |
| 344BA8917949F47F |  | slots `b` -> `q` |  | title+0x4502300 |
| 1AD78A0216DC5A93 |  | slots `b` -> `q` |  | title+0x4502360 |
| 98670C68D163C034 | IS_PLAYER_DEAD | bool IS_PLAYER_DEAD(bool p0) | db | title+0x4503060 |
| 978EC2DA73983EE3 | IS_PLAYER_FREE_AIMING_AT_ENTITY | bool IS_PLAYER_FREE_AIMING_AT_ENTITY(bool p0, Entity p1) | db | title+0x45030c0 |
| B41E31626C906982 | IS_PLAYER_FREE_AIMING | bool IS_PLAYER_FREE_AIMING(bool p0) | ours | Live 2026-12-08: works: true while the aim trigger is held. |
| A490FD69BDBE9F54 |  | slots `b` -> `q` |  | title+0x45031a0 |
| 07A98578D6B1A671 |  | slots `b` -> `q` |  | title+0x4503200 |
| BD224F14ACBC17C1 |  | slots `-` -> `q` |  | title+0x4503260 |
| F8F71B7DE5AE4019 | _IS_PLAYER_FREE_FOCUSING | bool _IS_PLAYER_FREE_FOCUSING(bool p0) | db | title+0x45032b0 |
| 93551A734004CA67 | IS_PLAYER_PLAYING | bool IS_PLAYER_PLAYING(bool p0) | db | title+0x4503310 |
| F06CA07CB9FA3991 | IS_PLAYER_TARGETTING_ANYTHING | bool IS_PLAYER_TARGETTING_ANYTHING(bool p0) | db | title+0x4503370 |
| E9977585D8076023 | IS_PLAYER_TARGETTING_ENTITY | bool IS_PLAYER_TARGETTING_ENTITY(bool p0, Entity p1, int p2) | db | title+0x45033d0 |
| 787C014AF7A11514 | IS_PLAYER_TELEPORT_ACTIVE | bool IS_PLAYER_TELEPORT_ACTIVE() | db | title+0x4503460 |
| FC9DAA97C5BAA3B1 |  | slots `-` -> `q` |  | title+0x45034b0 |
| 61A08CBC8E835091 |  | slots `b i` -> `q` |  | title+0x4503500 |
| 317FC19343F91A7B |  | slots `v` -> `q` |  | title+0x4503560 |
| BFAB5EA7388E1A98 |  | slots `-` -> `q` |  | title+0x45035c0 |
| 40077D8A2516D4DC |  | slots `-` -> `q` |  | title+0x4503610 |
| 618C23260BB535A9 |  | slots `-` -> `q` |  | title+0x4503660 |
| 7FDE211BF54D8DD8 |  | slots `-` -> `q` |  | title+0x45036b0 |
| 760409C0C75079C0 |  | slots `-` -> `q` |  | title+0x4503700 |
| 0250A25D02FF11AC |  | slots `-` -> `q` |  | title+0x4503750 |
| 2B97DF47AF6EA711 |  | slots `-` -> `q` |  | title+0x45037a0 |
| A4C7A256FEF781ED |  | slots `-` -> `q` |  | title+0x45037f0 |
| D91F18C8268DCF73 |  | slots `-` -> `q` |  | title+0x4503840 |
| 66290311F0CBB909 |  | slots `-` -> `q` |  | title+0x4503890 |
| 82569A0F4E9DDC34 | _IS_SPECIAL_ABILITY_ACTIVE | bool _IS_SPECIAL_ABILITY_ACTIVE(Entity p0, int p1) | db | title+0x45038e0 |
| A062B76B21937A68 | _IS_SPECIAL_ABILITY_ENABLED | bool _IS_SPECIAL_ABILITY_ENABLED(Entity p0, int p1) | db | title+0x4503960 |
| 8F65275C99A73674 |  | slots `i i i i` -> `q` |  | title+0x45039e0 |
| 78E472443269B83F |  | slots `i v i i` -> `q` |  | title+0x4503a50 |
| 80DAB6C990766F75 |  | slots `i` -> `q` |  | title+0x4503ac0 |
| 4C95611645602345 |  | slots `i` -> `q` |  | title+0x4503b20 |
| 6CCA5195C8F61FA8 |  | slots `i` -> `q` |  | title+0x4503b80 |
| CEB79E5C9BB2370A |  | slots `i` -> `q` |  | title+0x4503be0 |
| AAA541CDE20D92EE |  | slots `-` -> `q` |  | title+0x4503c40 |
| 4C2A12F35187DD87 |  | slots `v` -> `q` |  | title+0x4503c90 |
| F7EA3C00D74A1F86 |  | slots `v` -> `q` |  | title+0x4503cf0 |
| 11826210DD9800F0 |  | slots `-` -> `q` |  | title+0x4503d50 |
| 5C99C16D0BAD88EF |  | slots `v i` -> `-` |  | title+0x4503da0 |
| 9F27CDC3B3F9CCBF |  | slots `q i` -> `q` |  | title+0x4503e00 |
| 792FBBF0DA35D0F9 |  | slots `-` -> `-` |  | title+0x4503e60 |
| 99F1DCCA3222B48B |  | slots `b i i` -> `-` |  | title+0x4503ea0 |
| C4ED6B529523720E |  | slots `b i i` -> `-` |  | title+0x4503ef0 |
| 4FA3C27CD75EC409 | _MODIFY_INFINITE_TRAIL_VISION | void _MODIFY_INFINITE_TRAIL_VISION(Entity p0, int p1, int p2) | db | title+0x4503f40 |
| 91076E7ED67819C1 |  | slots `i` -> `-` |  | title+0x4503fc0 |
| 0658B9CA5C24C812 | _MODIFY_PLAYER_UI_PROMPT_FOR_PED | void _MODIFY_PLAYER_UI_PROMPT_FOR_PED(bool p0, Entity p1, int p2, int p3, bool p4) | db | title+0x4504010 |
| 0F91BE31F8AE2B9E | _MODIFY_PLAYER_UI_PROMPT | void _MODIFY_PLAYER_UI_PROMPT(bool p0, int p1, int p2, bool p3) | db | title+0x4504080 |
| C8CDC967C4EE1412 |  | slots `v i f i` -> `-` |  | title+0x45040e0 |
| EE600F22A0657B1F |  | slots `b i` -> `-` |  | title+0x4504150 |
| 0CF3C62C507E765A |  | slots `i i` -> `-` |  | title+0x45041a0 |
| 924B1FEF0B26A913 |  | slots `i i` -> `-` |  | title+0x45041f0 |
| FB9613A8A15AECAF |  | slots `b i` -> `-` |  | title+0x4504240 |
| D7A5B49889717E51 | _SET_PLAYER_DEAD_EYE_AURA_BY_HASH | void _SET_PLAYER_DEAD_EYE_AURA_BY_HASH(Entity p0, int p1, int p2) | db | title+0x4504290 |
| D552A25ECFC8B5DD |  | slots `q q i` -> `-` |  | title+0x4504310 |
| 5D4685E6C5EFEE4F |  | slots `-` -> `-` |  | title+0x4504390 |
| 0CC0B6F6B3F609C7 |  | slots `i i` -> `-` |  | title+0x45043d0 |
| 6D028598F91FEBEC |  | slots `i v` -> `-` |  | title+0x4504420 |
| 6471F11FF69D8A77 | PLAYER_PED_ID | Ped PLAYER_PED_ID() | db | title+0x4504480 |
| 33C12DA87A6E1196 |  | slots `b i` -> `-` |  | title+0x45044e0 |
| 16CA1E254AE061BD |  | slots `b f` -> `-` |  | title+0x4504530 |
| F646A4510EBC893F |  | slots `b i` -> `-` |  | title+0x4504580 |
| B330F335BBABBCF7 |  | slots `i` -> `q` |  | title+0x45045d0 |
| A0FF88CCEB14A8C0 |  | slots `i q` -> `-` |  | title+0x4504620 |
| 6123E19EF13A5583 |  | slots `i` -> `q` |  | title+0x4504670 |
| D4CB61185D342A33 |  | slots `i i` -> `q` |  | title+0x45046d0 |
| B48A4EDED52CC46D |  | slots `i` -> `q` |  | title+0x4504730 |
| FA3EA7E79BDE845D |  | slots `i` -> `-` |  | title+0x4504790 |
| DF53BC95D788C9F5 |  | slots `i` -> `-` |  | title+0x45047e0 |
| D8D8F1CE7E5BC02B |  | slots `v` -> `-` |  | title+0x4504830 |
| 10117A64433BD4FA |  | slots `v i q` -> `q` |  | title+0x4504890 |
| B448D91A495F1B5F |  | slots `-` -> `-` |  | title+0x4504900 |
| E63049942B4F0B55 |  | slots `i i` -> `-` |  | title+0x4504940 |
| 11FC6C41BCF22916 |  | slots `q` -> `q` |  | title+0x4504990 |
| 43248C3614268FBD |  | slots `q q` -> `q` |  | title+0x45049f0 |
| B25C555AF7717B77 |  | slots `q q` -> `q` |  | title+0x4504a50 |
| 2C9D74213EE6EBC6 |  | slots `q` -> `q` |  | title+0x4504ad0 |
| CE0D593AE3BF0383 |  | slots `-` -> `-` | stub | title+0x4504b30 |
| 45CF7A3B32D3D988 |  | slots `b q q` -> `q` |  | title+0x4504b70 |
| 8A98AA610C184525 |  | slots `i q` -> `-` |  | title+0x4504bf0 |
| 3E19E6E89A725429 |  | slots `i q` -> `-` |  | title+0x4504c50 |
| FFE8FBF09FF2555D |  | slots `? i` -> `-` |  | title+0x4504cb0 |
| 40CFD84F380A3AC0 |  | slots `i q` -> `-` |  | title+0x4504d00 |
| D3CF049D2B06083D |  | slots `-` -> `q` |  | title+0x4504d60 |
| 4C941FA2C85614FE |  | slots `i v v v i i i i i` -> `q` |  | title+0x4504dd0 |
| 19FD7C058006B8CD |  | slots `i q` -> `-` |  | title+0x4504ea0 |
| 9F9B421BBF06A4A4 |  | slots `i q` -> `-` |  | title+0x4504f00 |
| 738CECCD5D3E098C |  | slots `i q` -> `-` |  | title+0x4504f60 |
| 5223E33416987939 |  | slots `i q` -> `-` |  | title+0x4504fc0 |
| 2B0F9CBA8D1367CD |  | slots `x32 ? ? ? x32 ? ? ? x32 ? ? ? ? ? ? ? x32 ? ? ? q i` -> `q` |  | title+0x4505020 |
| 80354D9FD1E3C19F |  | slots `i v v v i i i i` -> `q` |  | title+0x45050e0 |
| 1B4FFB599E891ED5 |  | slots `i i q` -> `-` |  | title+0x45051a0 |
| AA91E3E128F036AA |  | slots `-` -> `q` |  | title+0x4505260 |
| EE97F74570FB187B |  | slots `i i` -> `-` |  | title+0x45052c0 |
| 0E602F844822A017 |  | slots `q` -> `q` |  | title+0x4505310 |
| 52BAA7CC38F38D5B |  | slots `-` -> `-` | stub | title+0x4505370 |
| C450180DA3DD9F1F |  | slots `-` -> `-` |  | title+0x45053b0 |
| 0BEF45D465F8523F |  | slots `v f` -> `-` |  | title+0x45053f0 |
| 58ECF63BF0556EC8 |  | slots `i v f` -> `-` |  | title+0x4505450 |
| 33E6427C2AD626D6 |  | slots `i` -> `-` |  | title+0x45054b0 |
| 4D8B7D649E5D1135 | RESET_PLAYER_INPUT_GAIT | void RESET_PLAYER_INPUT_GAIT(bool p0) | db | title+0x4505c00 |
| FBAEC2554BC03245 |  | slots `q q i i` -> `-` |  | title+0x4505c50 |
| 5C6F8422C801AE63 |  | slots `q q i` -> `-` |  | title+0x4505cd0 |
| EE166C178BAE6C3F |  | slots `b` -> `-` |  | title+0x4505d50 |
| E5D63792B56C6889 |  | slots `b` -> `-` |  | title+0x4505da0 |
| A124491FF5466661 |  | slots `-` -> `-` |  | title+0x4505df0 |
| 5F097CD78E049BE2 |  | slots `-` -> `-` |  | title+0x4505e30 |
| DAAF288E4A0E2383 |  | slots `b` -> `-` |  | title+0x4505e70 |
| 1F8E421B2B0BE4E2 |  | slots `i` -> `-` |  | title+0x4505ec0 |
| 6C50D96D6EBF8E00 | _SET_AI_PLAYER_DEFENSE_MODIFIER_AGAINST_AI | void _SET_AI_PLAYER_DEFENSE_MODIFIER_AGAINST_AI(bool p0, float p1) | db | title+0x4505f10 |
| F4450B5400C2BB2D |  | slots `i` -> `-` |  | title+0x4505f60 |
| FF04DAC2F12D72B5 |  | slots `i i i i i i` -> `-` |  | title+0x4505fb0 |
| FB6FD02E5B5417ED |  | slots `q q f` -> `-` |  | title+0x4506020 |
| C049EED3DA515380 |  | slots `i i` -> `-` |  | title+0x45060b0 |
| 3EE8264B24D69DA8 |  | slots `i f` -> `-` |  | title+0x4506100 |
| 9A558B3E4F762C70 |  | slots `i i i` -> `-` |  | title+0x4506150 |
| 9BC489587F2FAA6A |  | slots `v f i` -> `-` |  | title+0x45061b0 |
| 120682EEA28614CE |  | slots `q` -> `-` |  | title+0x4506210 |
| 8157FC4FAB4EF884 |  | slots `b i` -> `-` |  | title+0x4506260 |
| E51744387071BD00 |  | slots `i` -> `-` |  | title+0x45062b0 |
| A9E47CBABF8E33DD |  | slots `i` -> `-` |  | title+0x4506300 |
| 8D5494F147225499 |  | slots `i i` -> `-` |  | title+0x4506350 |
| EDDAD55304277265 |  | slots `i` -> `-` |  | title+0x45063a0 |
| 34F56E76DC3AA7C8 |  | slots `i` -> `-` |  | title+0x45063f0 |
| B75562FC1AFDD722 |  | slots `b q q i` -> `-` |  | title+0x4506440 |
| 4FBF328F0E1881D9 |  | slots `b q q i` -> `-` |  | title+0x45064c0 |
| 6FA839AEDCE7E1F0 |  | slots `i` -> `-` |  | title+0x4506540 |
| 9A6A856B3A41D3AB |  | slots `i` -> `-` |  | title+0x4506590 |
| 2DE77B7763A8DBB0 |  | slots `v i f` -> `-` |  | title+0x45065e0 |
| 4EC4A0C4EDAF53C4 |  | slots `v i f` -> `-` |  | title+0x4506640 |
| F5D69687CA910266 |  | slots `v i f` -> `-` |  | title+0x45066a0 |
| 1A909A105245CF7D |  | slots `v i` -> `-` |  | title+0x4506700 |
| 40BAB5B3BF4A5426 |  | slots `v i i f f` -> `-` |  | title+0x4506760 |
| D83F573FD2C90F1C |  | slots `v i f` -> `-` |  | title+0x45067d0 |
| 96E1A749575028DD |  | slots `i f` -> `-` |  | title+0x4506830 |
| F01696A418381024 |  | slots `i f` -> `-` |  | title+0x4506880 |
| 35C71FAC24C9D519 |  | slots `i v` -> `-` |  | title+0x45068d0 |
| C0BACCE30B51C3D2 |  | slots `i v` -> `-` |  | title+0x4506930 |
| 7EB0DE33FDE2E64E |  | slots `i f` -> `-` |  | title+0x4506990 |
| 30C8ED8D2018A988 |  | slots `i f` -> `-` |  | title+0x45069e0 |
| 8472E3D7B337BF50 |  | slots `i i` -> `-` |  | title+0x4506a30 |
| 6DE1B7DFF88BCCBE |  | slots `i v` -> `-` |  | title+0x4506a80 |
| FD87F42BFDE69021 |  | slots `i i` -> `-` |  | title+0x4506ae0 |
| 36689205015F57C6 |  | slots `i v` -> `-` |  | title+0x4506b30 |
| 878AF648126F5AA0 |  | slots `i b` -> `-` |  | title+0x4506b90 |
| E998671F8936516F |  | slots `i i` -> `-` |  | title+0x4506be0 |
| E0550C30FFE276C6 |  | slots `b b i` -> `-` |  | title+0x4506c30 |
| 370CEFE995818886 | _SET_MAX_AMBIENT_PED_DENSITY_MULTIPLIER | void _SET_MAX_AMBIENT_PED_DENSITY_MULTIPLIER(float cap) | ours | title+0x4506C90 -> 0x3B6E490. Ceiling on ambient people density (title+0x6D31B58, 0..1, kept until set again). Checked live 2026-12-12 (0.5 then 1.0). |
| 78EDA3613BACC1C1 |  | slots `f` -> `-` |  | title+0x4506ce0 |
| 5C14911DCD0BCDF9 |  | slots `v f` -> `-` |  | title+0x4506d30 |
| BC6E96708F707FD3 |  | slots `i` -> `-` |  | title+0x4506d90 |
| C38B72A5450365B5 |  | slots `i i` -> `-` |  | title+0x4506de0 |
| 23B6603D00ED49EC |  | slots `q` -> `-` |  | title+0x4506e30 |
| BFECBD7BB26944AA |  | slots `b f` -> `-` |  | title+0x4506e80 |
| 4D5F7DEC800379F1 |  | slots `b q q` -> `-` |  | title+0x4506ed0 |
| ABFD1F427D5D3214 |  | slots `i` -> `-` |  | title+0x4506f50 |
| 105DBD64EA6217F7 |  | slots `q q` -> `-` |  | title+0x4506fa0 |
| 109F8E3B535BA223 | _SET_PLAYER_CAN_PICKUP_HAT | void _SET_PLAYER_CAN_PICKUP_HAT(bool p0, bool p1) | db | title+0x4507d10 |
| D9EE36D7A7D55161 |  | slots `i i i` -> `-` |  | title+0x4507d60 |
| 1AC032FA6C0B6635 | _SET_PLAYER_DEFENSE_TYPE_MODIFIER | void _SET_PLAYER_DEFENSE_TYPE_MODIFIER(bool p0, int p1, float p2) | db | title+0x4507db0 |
| 255C369E30953857 |  | slots `b v i i` -> `-` |  | title+0x4507e00 |
| 514D02F02A033E99 | SET_PLAYER_FORCED_AIM | void SET_PLAYER_FORCED_AIM(bool p0, bool p1, Vector3 p2, int p3, int p4, bool p5) | db | title+0x4507e70 |
| 920468BD6B92B932 | _SET_PLAYER_HAS_DISCOVERED_CHARACTER_NAME_SP | void _SET_PLAYER_HAS_DISCOVERED_CHARACTER_NAME_SP(bool p0, int p1, int p2, bool p3, bool p4) | db | title+0x4507ef0 |
| B47AFE1F79A7F3AB |  | slots `q q i i` -> `-` |  | title+0x4507f50 |
| 14308F2177663DBB | SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER | void SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER(bool p0, float p1) | db | title+0x4507fd0 |
| 7FB384F8DD8F14DF |  | slots `b i` -> `-` |  | title+0x4508020 |
| AC416AA38CE5CC87 |  | slots `b v q` -> `-` |  | title+0x4508070 |
| 77F2547ADB18F370 |  | slots `b f` -> `-` |  | title+0x45080d0 |
| 2DF725BF818561D3 |  | slots `b i i i` -> `-` |  | title+0x4508120 |
| 653DF80E741CFB2E |  | slots `b v v f f` -> `q` |  | title+0x4508180 |
| 04319582B1596E77 | _SET_PLAYER_LOCAL_ACCURACY_FLOOR_MODIFIER | void _SET_PLAYER_LOCAL_ACCURACY_FLOOR_MODIFIER(bool p0, float p1) | db | title+0x4508200 |
| 7E33202D1FBB8210 | SET_PLAYER_SIMULATE_AIMING | void SET_PLAYER_SIMULATE_AIMING(bool p0, bool p1) | db | title+0x4508250 |
| 21568C7116B0B85B |  | slots `q q i i` -> `-` |  | title+0x45082a0 |
| 74C5D2DAF356C98E |  | slots `q q i f` -> `-` |  | title+0x4508320 |
| F6D6BFE6D03EA251 |  | slots `q q i q` -> `-` |  | title+0x45083b0 |
| 5C7300FDB87C96D6 |  | slots `q q i i` -> `-` |  | title+0x4508430 |
| 6880512C68E877A4 |  | slots `b i i` -> `-` |  | title+0x45084b0 |
| E62D59D72E80E65E |  | slots `q q i` -> `-` |  | title+0x4508500 |
| BFE18CFD29956BE0 | SET_PLAYER_TARGETING_MODE | void SET_PLAYER_TARGETING_MODE(int p0, bool p1) | db | title+0x4508580 |
| 3D243633C505CAE3 |  | slots `b f` -> `-` |  | title+0x45085d0 |
| AE02983B35A67F71 |  | slots `b v q` -> `-` |  | title+0x4508620 |
| DE0658B8A0336CC0 |  | slots `i q` -> `-` |  | title+0x4508680 |
| 0321DB0FF7E8A7FE |  | slots `i b` -> `-` |  | title+0x45086d0 |
| 68AB1A770D784686 |  | slots `i f` -> `-` |  | title+0x4508720 |
| BC6DD5B70B37AD93 |  | slots `i f` -> `-` |  | title+0x4508770 |
| 83F2E001054E1B01 |  | slots `i f` -> `-` |  | title+0x45087c0 |
| DCB62106D19F9F6E |  | slots `i f` -> `-` |  | title+0x4508810 |
| 3F29BC097139E9E0 |  | slots `i` -> `-` |  | title+0x4508860 |
| 2A5FB5EBF1CD7145 |  | slots `i` -> `-` |  | title+0x45088b0 |
| B73A05ABFF4ED420 |  | slots `i` -> `-` |  | title+0x4508900 |
| E511D254B392363D |  | slots `i i` -> `-` |  | title+0x4508950 |
| F876C0378780331F |  | slots `b f f` -> `-` |  | title+0x45089a0 |
| 3AF152C8B50EC629 |  | slots `b f` -> `-` |  | title+0x4508a00 |
| 7CFBFA5CE1F132D0 |  | slots `f` -> `-` |  | title+0x4508a50 |
| 52D6F505B13A14A4 |  | slots `i` -> `-` |  | title+0x4508aa0 |
| 4C0C8FDC23977D64 | _SET_SHOW_INFO_CARD | void _SET_SHOW_INFO_CARD(bool p0, bool p1) | db | title+0x4508af0 |
| 5FA523DCFF45CCC2 | _SET_SPECIAL_ABILITY_TYPE | void _SET_SPECIAL_ABILITY_TYPE(Entity p0, int p1, int p2) | db | title+0x4508b40 |
| 58ED5B3D7759DB80 |  | slots `i f` -> `-` |  | title+0x4508bc0 |
| 7F915646B0FA53CA |  | slots `i f` -> `-` |  | title+0x4508c10 |
| B99BA0E3611EFFBB |  | slots `i i` -> `-` |  | title+0x4508c60 |
| 87AEEACD9CD27646 |  | slots `i i` -> `-` |  | title+0x4508cb0 |
| 7EC277E8679C958F |  | slots `i i` -> `-` |  | title+0x4508d00 |
| 4FA3A918D3A62600 |  | slots `i f` -> `-` |  | title+0x4508d50 |
| 57B35A271FB52BD2 |  | slots `v f i` -> `-` |  | title+0x4508da0 |
| 30E8571B2AD85E6A |  | slots `v f f` -> `-` |  | title+0x4508e00 |
| B99A6A1A02BBBC84 |  | slots `i` -> `-` |  | title+0x4508e60 |
| 5B05B42C8B16249B |  | slots `i` -> `-` |  | title+0x4508eb0 |
| 37108DFD10146EFA |  | slots `i` -> `-` |  | title+0x4508f00 |
| B38E458478468B1A |  | slots `v i` -> `-` |  | title+0x4508f50 |
| DB92BB9C153F1B6B |  | slots `v i` -> `-` |  | title+0x4508fb0 |
| 6A9862855B3B2CB4 |  | slots `q` -> `-` |  | title+0x4509010 |
| B916583434FD0762 |  | slots `b f` -> `-` |  | title+0x4509060 |
| F48DDC9DEA4ABEAA |  | slots `i q` -> `-` |  | title+0x45090b0 |
| BDD3BCAA05F3F9C3 | SIMULATE_PLAYER_INPUT_GAIT | void SIMULATE_PLAYER_INPUT_GAIT(bool p0, float p1, int p2, float p3, bool p4, bool p5) | db | title+0x4509100 |
| E0D1FF3D2AB4AA5C |  | slots `v i f` -> `-` |  | title+0x4509170 |
| D4EA5753445EBFF9 | _SPECIAL_ABILITY_SET_ACTIVATE | void _SPECIAL_ABILITY_SET_ACTIVATE(Entity p0, int p1) | db | title+0x45091d0 |
| 10FE878A519C8447 | _SPECIAL_ABILITY_SET_DISABLED | void _SPECIAL_ABILITY_SET_DISABLED(Entity p0, int p1, int p2) | db | title+0x4509250 |
| 0C6D702E1CFE82CE |  | slots `q` -> `q` |  | title+0x45092d0 |
| A12259A42077DD3A | START_PLAYER_TELEPORT | void START_PLAYER_TELEPORT(bool p0, Entity p1, float p2, bool p3, int p4, int p5, int p6, int p7, Any p8) | db | title+0x4509330 |
| B99FE417F7A7479E | STOP_PLAYER_TELEPORT | void STOP_PLAYER_TELEPORT() | db | title+0x45093d0 |
| 1FA587E85DE97A2A |  | slots `q q i` -> `-` |  | title+0x4509410 |
| C6BE24CDE9C138D4 |  | slots `i` -> `-` |  | title+0x4509490 |
| 644F42ECD6C19481 |  | slots `i` -> `-` |  | title+0x45094e0 |
| 16C336425232BA14 |  | slots `q` -> `q` |  | title+0x4509530 |
| DEDAFF13C9A5FF1F |  | slots `i q` -> `q` |  | title+0x4509590 |
| 484BDE13288DF543 |  | slots `i i i q` -> `q` |  | title+0x45095f0 |
| 6A6B0A7AC35D2D29 |  | slots `i i i q` -> `q` |  | title+0x4509650 |
| 2082B2A2816D154D |  | slots `i i i q` -> `q` |  | title+0x45096b0 |
| D4A05A2A942363DA |  | slots `i i i q` -> `q` |  | title+0x4509710 |
| BECF73D91A46571D |  | slots `i i i q` -> `q` |  | title+0x4509770 |
| EDA1A08A5A88D791 |  | slots `i i i q` -> `q` |  | title+0x45097d0 |
| 7C8D371B53AD0347 |  | slots `i i i q` -> `q` |  | title+0x4509830 |
| 8C7E3B143C915291 |  | slots `i q` -> `q` |  | title+0x4509890 |
| 6537F43C1BA186C5 |  | slots `i i q` -> `q` |  | title+0x45098f0 |
| B0376315DFDECD2D |  | slots `i i q` -> `q` |  | title+0x4509950 |
| 3485F4AEA9569DED |  | slots `i i q` -> `q` |  | title+0x45099b0 |
| E039897F40DCC014 |  | slots `i i q` -> `q` |  | title+0x4509a10 |
| 838FC95D5910AAFA |  | slots `i i q` -> `q` |  | title+0x4509a70 |
| C6396759E4A85D45 |  | slots `i i q` -> `q` |  | title+0x4509ad0 |
| 4E2819059500D803 |  | slots `i i q` -> `q` |  | title+0x4509b30 |
| BB8624235B4B2E37 |  | slots `i i q` -> `q` |  | title+0x4509b90 |
| 382E44B1F99F91B5 |  | slots `i q` -> `q` |  | title+0x4509bf0 |
| 6C86541175C8A400 |  | slots `i b q` -> `q` |  | title+0x4509c50 |
| 4DE9EE52F9F0508C |  | slots `i q` -> `q` |  | title+0x4509cb0 |
| 45E7400267E0181B |  | slots `i i i q` -> `q` |  | title+0x4509d10 |
| 65C66DBA6C3C6A4B |  | slots `i i i q` -> `q` |  | title+0x4509d70 |
| 5200D00C0C67AB21 |  | slots `i` -> `q` |  | title+0x4509dd0 |
| A879DC766CAD02DF |  | slots `i i q` -> `q` |  | title+0x4509e30 |
| 6AB115D955C103DB |  | slots `i q` -> `q` |  | title+0x4509e90 |
| A04DB08D465E063D |  | slots `i q` -> `q` |  | title+0x4509ef0 |
| 1D3E605C8C266E8F |  | slots `i q` -> `q` |  | title+0x4509f50 |
| 452DF102B925F743 |  | slots `i i q` -> `q` |  | title+0x4509fb0 |
| 48C6960883FA7617 |  | slots `i i q` -> `q` |  | title+0x450a010 |
| 4120447EF3E09F9E |  | slots `i q` -> `q` |  | title+0x450a070 |
| 67EA04702D722FD5 |  | slots `i i q` -> `q` |  | title+0x450a0d0 |
| 0872A3BC859C70FC |  | slots `i i q` -> `q` |  | title+0x450a130 |
| 1F92EB6E86D71533 |  | slots `i i i q` -> `q` |  | title+0x450a190 |
| CD925ECB4523357F |  | slots `i q` -> `q` |  | title+0x450a1f0 |
| BA435D08165B8026 |  | slots `i b q` -> `q` |  | title+0x450a250 |
| 0272DACEE5EA99AD |  | slots `i q` -> `q` |  | title+0x450a2b0 |
| F9576EEE796A546A |  | slots `v i` -> `-` |  | title+0x450a310 |
| D5763288B2950DA6 |  | slots `i` -> `-` |  | title+0x450a370 |
| 0F47A25C1177B3F4 |  | slots `q` -> `-` |  | title+0x450a3c0 |
| 4A921D6297615511 |  | slots `i` -> `-` |  | title+0x450a410 |
| 6FB943AA32795E6E |  | slots `i i` -> `-` |  | title+0x450a460 |
| C0A47B91D6754971 |  | slots `i` -> `-` |  | title+0x450a4b0 |
| EEBFB3D7E307FE5E |  | slots `-` -> `-` |  | title+0x450a500 |
| 5FA7F3EA1E9AB816 |  | slots `q` -> `-` |  | title+0x450a540 |
| 68BFF247DAC48441 |  | slots `b q q` -> `q` |  | title+0x450a590 |
| C0AA44A215CB8933 |  | slots `i q` -> `-` |  | title+0x450a610 |
| 4940038CC22DA48C |  | slots `v` -> `q` |  | title+0x450a670 |
| 1398B9B9FEC0649D |  | slots `i q` -> `-` |  | title+0x450a6d0 |
| A39FA4DD3F91F338 |  | slots `i` -> `-` |  | title+0x450a730 |
| D00BBC05BA38C563 |  | slots `i` -> `-` |  | title+0x450a780 |
| 9AFBCFD872BA77EC |  | slots `i q` -> `-` |  | title+0x450a7d0 |
| 9CC6DDA5C7E2C82E |  | slots `i q` -> `-` |  | title+0x450a830 |
| 85D46A373AFC11FC |  | slots `i q` -> `-` |  | title+0x450a890 |
| 49C4F0018C4927CC |  | slots `i q` -> `-` |  | title+0x450a8f0 |
| 00F6E2618E1D85F7 |  | slots `i` -> `-` |  | title+0x450a950 |
| 3DF5AF260BEF017B |  | slots `i i` -> `-` |  | title+0x450a9a0 |
| 49FA947272EDF6CF |  | slots `q` -> `-` |  | title+0x450a9f0 |
| 3CEB6BF68C309CC0 |  | slots `i i` -> `-` |  | title+0x450aaa0 |
| F707E2C0E9A5A84B |  | slots `q q` -> `-` |  | title+0x450aaf0 |
| 1347937AA833A71A |  | slots `b v v i i f v` -> `-` |  | title+0x450ab60 |
| B4C04754C63F26C5 |  | slots `b v v i` -> `-` |  | title+0x450ac00 |
| 8D34043E3C6231B9 | UPDATE_PLAYER_TELEPORT | bool UPDATE_PLAYER_TELEPORT(bool p0, Any p1) | db | title+0x450ac70 |
| 81B7D300CAD6E34D |  | slots `i i` -> `-` |  | title+0x450acd0 |
