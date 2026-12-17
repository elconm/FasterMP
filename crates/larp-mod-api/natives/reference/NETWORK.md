# NETWORK

| hash | name | signature | status | notes |
|---|---|---|---|---|
| 06DFF16076FDC044 | GET_NETWORK_TIME_ACCURATE | int GET_NETWORK_TIME_ACCURATE() | db | title+0x4c136e0 |
| 605594B785AB7801 | GET_NETWORK_TIME | int GET_NETWORK_TIME() | db | title+0x4c13730 |
| 0BA017E7BE1AA375 |  | slots `v i i q` -> `q` |  | title+0x4c13780 |
| 04D5B3652DDC5779 |  | slots `v i i q` -> `q` |  | title+0x4c137f0 |
| E2B9000F5D3903FC | GET_TIME_DIFFERENCE | int GET_TIME_DIFFERENCE(int p0, int p1) | db | title+0x4c13d70 |
| A080DE528DD57632 |  | slots `v` -> `f` |  | title+0x4c13dd0 |
| 766B9DF8ECAC0781 | NETWORK_HAS_AGE_RESTRICTIONS | bool NETWORK_HAS_AGE_RESTRICTIONS() | db | title+0x4c13e40 |
| 3B2296A3689A826F |  | slots `-` -> `q` | stub | title+0x4c13e90 |
| 1EEF0DE8A8245FB6 | NETWORK_ARE_HANDLES_THE_SAME | bool NETWORK_ARE_HANDLES_THE_SAME(Any p0, Any p1) | db | title+0x4c147a0 |
| 12B59CE98E74147F |  | slots `-` -> `-` | stub | title+0x4c14800 |
| F97551FBB528A0AE |  | slots `i q` -> `q` |  | title+0x4c14840 |
| 7B86339EA7F31BBC | NETWORK_CAN_BAIL | Any NETWORK_CAN_BAIL() | stub | STUB in this build (IDA: the handler calls no worker): returns false. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 5FC24D5E36ADEC2C |  | slots `? q i` -> `q` |  | title+0x4c148f0 |
| 8B21E109D57EED56 | NETWORK_CHECK_ACCESS_AND_ALERT_IF_FAIL | Any NETWORK_CHECK_ACCESS_AND_ALERT_IF_FAIL() | stub | STUB in this build (IDA: the handler calls no worker): returns false. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 7CA254F9DFD62ED1 |  | slots `q` -> `q` |  | title+0x4c149b0 |
| E469432E8083F500 |  | slots `q q` -> `q` |  | title+0x4c14a10 |
| B8623387387D86A6 | NETWORK_GET_ENTITY_IS_NETWORKED | Any NETWORK_GET_ENTITY_IS_NETWORKED(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): returns false. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| BC36A7C1593F878B | _NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID | Any _NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): returns 255 (no player). The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| FABC43C22287F902 |  | slots `-` -> `q` | stub | title+0x4c14b10 |
| 94993271179FAE87 | NETWORK_GET_LOCAL_HANDLE | void NETWORK_GET_LOCAL_HANDLE(Any p0) | db | title+0x4c14b60 |
| 0A5F5B6231A09763 | NETWORK_GET_PLAYER_FROM_GAMER_HANDLE | Any NETWORK_GET_PLAYER_FROM_GAMER_HANDLE(Any p0) | stub | STUB in this build (IDA: the handler calls no worker): returns 255 (no player). The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| DA9EFD8793F1D1FE | NETWORK_GET_PLAYER_INDEX_FROM_PED | bool NETWORK_GET_PLAYER_INDEX_FROM_PED(Entity p0) | db | title+0x4c14c00 |
| 3F5312683BF8A426 |  | slots `q q` -> `-` |  | title+0x4c14c60 |
| 9616ACA1D6EF9966 | NETWORK_GET_THIS_SCRIPT_IS_NETWORK_SCRIPT | Any NETWORK_GET_THIS_SCRIPT_IS_NETWORK_SCRIPT() | stub | STUB in this build (IDA: the handler calls no worker): returns false. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 281E882D2BA347E8 | NETWORK_HANDLE_FROM_FRIEND | void NETWORK_HANDLE_FROM_FRIEND(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): does nothing. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 29E1A3B35F02DE41 | NETWORK_HANDLE_FROM_MEMBER_ID | void NETWORK_HANDLE_FROM_MEMBER_ID(Any p0, Any p1) | db | title+0x4c14d40 |
| 938C494CC7714D47 | NETWORK_HANDLE_FROM_PLAYER | void NETWORK_HANDLE_FROM_PLAYER(Any p0, Any p1) | db | title+0x4c14db0 |
| 16F673F7EF8D8444 |  | slots `q q` -> `-` |  | title+0x4c14e00 |
| 078513A3232AE227 | NETWORK_HANDLE_FROM_USER_ID | void NETWORK_HANDLE_FROM_USER_ID(Any p0, Any p1) | db | title+0x4c14e70 |
| 1FDEAE79B2C9F8F0 | NETWORK_HAS_CONTROL_OF_NETWORK_ID | Any NETWORK_HAS_CONTROL_OF_NETWORK_ID(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): returns true. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 30D35713A7A8A53C | NETWORK_HASH_FROM_GAMER_HANDLE | int NETWORK_HASH_FROM_GAMER_HANDLE(Any p0) | db | title+0x4c14f30 |
| 1BBE0783347BF462 |  | slots `-` -> `q` |  | title+0x4c14f90 |
| F571BECC908646C4 | NETWORK_IS_HANDLE_VALID | bool NETWORK_IS_HANDLE_VALID(Any p0) | db | title+0x4c14fe0 |
| 19F9E54A7C32665E | NETWORK_IS_HOST_OF_THIS_SCRIPT | Any NETWORK_IS_HOST_OF_THIS_SCRIPT() | stub | STUB in this build (IDA: the handler calls no worker): returns true. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 3BCD389ECE902BE9 |  | slots `-` -> `q` | stub | title+0x4c15090 |
| 4834287BC35A7093 | NETWORK_IS_PLAYER_A_PARTICIPANT | bool NETWORK_IS_PLAYER_A_PARTICIPANT(bool p0) | db | title+0x4c150e0 |
| 968C1ECA47202CF2 | NETWORK_IS_PLAYER_ACTIVE | bool NETWORK_IS_PLAYER_ACTIVE(bool p0) | db | title+0x4c15140 |
| A1256E98DAA5A109 | NETWORK_IS_PLAYER_INDEX_VALID | bool NETWORK_IS_PLAYER_INDEX_VALID(bool p0) | db | title+0x4c151a0 |
| E3A87DD4FB9152ED |  | slots `i q` -> `q` |  | title+0x4c15200 |
| 68F3A3FA45CE9514 |  | slots `-` -> `q` | stub | title+0x4c15260 |
| D050042F598F4C99 | NETWORK_REQUEST_CONTROL_OF_NETWORK_ID | void NETWORK_REQUEST_CONTROL_OF_NETWORK_ID(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): does nothing. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 38A1A230BEAB4827 | _NETWORK_RESURRECT_LOCAL_PLAYER_2 | void _NETWORK_RESURRECT_LOCAL_PLAYER_2(Any p0, Any p1, Any p2, Any p3, Any p4, Any p5, Any p6, Any p7, Any p8, Any p9, Any p10, Any p11) | db | title+0x4c152f0 |
| 557C530415DC3B61 | NETWORK_RESURRECT_LOCAL_PLAYER | void NETWORK_RESURRECT_LOCAL_PLAYER(Vector3 pos, float heading, int p2, Any unused, Vector3 p4, bool p5) | ours | title+0x4C15360 -> title+0x4C1DAD0. Works in free roam (no network needed): brings the dead local player back at pos, heading in RADIANS. Slot 4 is not read; p5 picks flags 73 (true) or 77 (false). FasterMP: world::resurrect. |
| B156FF787B8057AC |  | slots `q` -> `-` |  | title+0x4c153e0 |
| B84489C0821288C7 |  | slots `-` -> `-` | stub | title+0x4c15430 |
| C7A904DF8538ADEF | NETWORK_SET_SCRIPT_READY_FOR_EVENTS | void NETWORK_SET_SCRIPT_READY_FOR_EVENTS(bool p0) | db | title+0x4c15470 |
| 07B414C1EA578383 |  | slots `-` -> `-` |  | title+0x4c154c0 |
| EADE61AC0844F396 |  | slots `i` -> `q` |  | title+0x4c15500 |
| F790D5CA9BC464E8 |  | slots `v f f` -> `-` |  | title+0x4c15560 |
| B29ADB63B686DF13 |  | slots `i i f` -> `-` |  | title+0x4c155c0 |
| C0451B94F722C6BE |  | slots `i i` -> `-` |  | title+0x4c15610 |
| C40F157BEC0A6D03 |  | slots `i i f i i` -> `-` |  | title+0x4c15660 |
| E0ACE4E7BFA22104 |  | slots `i i i i` -> `-` |  | title+0x4c156d0 |
| 075D4E7737AA2C14 |  | slots `-` -> `-` |  | title+0x4c15730 |
| 948D6884F406F344 |  | slots `-` -> `-` |  | title+0x4c15770 |
| 5A73D8FC1A9CBB6E |  | slots `f` -> `-` |  | title+0x4c157b0 |
| DABC8A2006B5F2A4 | NETWORK_SPAWN_CONFIG_SET_FLAGS | void NETWORK_SPAWN_CONFIG_SET_FLAGS(int p0) | db | title+0x4c15800 |
| 0951D0CBA6A88866 | NETWORK_SPAWN_CONFIG_SET_GROUND_TO_ROOT_OFFSET | void NETWORK_SPAWN_CONFIG_SET_GROUND_TO_ROOT_OFFSET(float p0) | db | title+0x4c15850 |
| 110CC45544E1373D |  | slots `q q` -> `-` |  | title+0x4c158a0 |
| 0434E92F06C192B2 |  | slots `f` -> `-` |  | title+0x4c15910 |
| 9949A125D979426A |  | slots `v` -> `-` |  | title+0x4c15960 |
| 6EEFBF06423398E4 | _NETWORK_SPAWN_CONFIG_SET_LEVEL_WATER_DEPTH | void _NETWORK_SPAWN_CONFIG_SET_LEVEL_WATER_DEPTH(int p0) | db | title+0x4c159c0 |
| 80B8CBB6ACCA7A53 |  | slots `i` -> `-` |  | title+0x4c15a10 |
| 6C9D7ED984C00D2E |  | slots `b` -> `-` |  | title+0x4c15a60 |
| E7D5CA98441B87C8 |  | slots `f` -> `-` |  | title+0x4c15ab0 |
| 2C2F8EDD73C80E8F |  | slots `f` -> `-` |  | title+0x4c15b00 |
| 84673F72F9F7CD90 | NETWORK_SPAWN_CONFIG_SET_TUNING_FLOAT | void NETWORK_SPAWN_CONFIG_SET_TUNING_FLOAT(int p0, float p1) | db | title+0x4c15b50 |
| 086F87AEE620131E |  | slots `q` -> `-` |  | title+0x4c15ba0 |
| 2B84C7B230DC54A4 |  | slots `v` -> `-` |  | title+0x4c15bf0 |
| F0DFFDE059C1B0FA |  | slots `-` -> `-` |  | title+0x4c15c50 |
| 865ECCD833FB256E |  | slots `i` -> `-` |  | title+0x4c15c90 |
| 8DA7CBB0391AC350 |  | slots `i` -> `q` |  | title+0x4c15ce0 |
| FCD1F30D09AB4611 |  | slots `i i q` -> `-` |  | title+0x4c15d40 |
| 98DD817C6CDB3EDC |  | slots `i` -> `q` |  | title+0x4c15d90 |
| 528F0329465B2DE0 |  | slots `i` -> `q` |  | title+0x4c15df0 |
| 72C7F66A4407ABB9 |  | slots `i` -> `q` |  | title+0x4c15e50 |
| 446FC7298C97197C | NETWORK_UNREGISTER_NETWORKED_ENTITY | void NETWORK_UNREGISTER_NETWORKED_ENTITY(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): does nothing. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 47D536F28EAECA0B | REMOVE_ALL_STICKY_BOMBS_FROM_ENTITY | void REMOVE_ALL_STICKY_BOMBS_FROM_ENTITY(Any p0, Any p1) | stub | STUB in this build (IDA: the handler calls no worker): does nothing. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 908FD97ABB8ECB62 |  | slots `-` -> `-` | stub | title+0x4c16290 |
| 9C50EA5369F459D8 |  | slots `-` -> `-` | stub | title+0x4c162d0 |
| 77059C371FA17E57 | SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES | void SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES(Any p0, Any p1, Any p2) | stub | STUB in this build (IDA: the handler calls no worker): does nothing. The console build has no net-object layer: entity replication, ownership and migration natives are all stubs, so FasterMP replicates on its own (crates/larp-net). |
| 5662B4D94D52A2D6 | NETWORK_TRY_ACCESS_TUNABLE_BOOL_HASH | bool NETWORK_TRY_ACCESS_TUNABLE_BOOL_HASH(int p0, int p1, bool p2) | db | title+0x4c17f00 |
| 69C5F4C25BE3A6C6 |  | slots `i f` -> `f` |  | title+0x4c17f60 |
| 5CC58B425D05D95C |  | slots `i i` -> `q` |  | title+0x4c17fc0 |
| C98E688B5DA1FF94 | NETWORK_TRY_ACCESS_TUNABLE_INT_HASH | int NETWORK_TRY_ACCESS_TUNABLE_INT_HASH(int p0, int p1, int p2) | db | title+0x4c18020 |
| D648B8B1C7FFB862 |  | slots `v` -> `-` |  | title+0x4c18080 |
| E62A9E552D9C4407 |  | slots `-` -> `-` | stub | title+0x4c180e0 |
| 4E8B8FB65B80AA74 |  | slots `v` -> `q` |  | title+0x4c18120 |
| D0E93B68BF567D00 |  | slots `q q` -> `q` |  | title+0x4c18180 |
| 7C8AC0F560017D7F |  | slots `v v` -> `f` |  | title+0x4d01ee0 |
| 90F8BA5B0E2D4FCE |  | slots `f` -> `f` |  | title+0x4d01f40 |
| 06F98A13115019C0 |  | slots `v v` -> `v` |  | title+0x4d01f90 |
| 4449261FC4102397 |  | slots `v v` -> `f` |  | title+0x4d01ff0 |
| ABF30063C8C9F685 |  | slots `v v` -> `f` |  | title+0x4d02050 |
| 81850B13F1D13E85 |  | slots `v` -> `v` |  | title+0x4d020b0 |
| 5E0BCBEB228DF00B |  | slots `v` -> `v` |  | title+0x4d02110 |
| 1D0555307B605F8A |  | slots `v v f` -> `q` |  | title+0x4d02170 |
| 41BD4E31917C5AEF |  | slots `f v v` -> `v` |  | title+0x4d021d0 |
| 61E0D6465AD78AFB |  | slots `v v b b v` -> `v` |  | title+0x4d02240 |
| 7640533B8ABF1655 |  | slots `v v v b b b` -> `v` |  | title+0x4d022c0 |
| AE4D2A87E110B846 |  | slots `f v v` -> `v` |  | title+0x4d02350 |
| 25FF7C675A285834 |  | slots `v` -> `v` |  | title+0x4d023c0 |
| 527163D2EBCE5901 |  | slots `v` -> `f` |  | title+0x4d02420 |
| 83BA93D87006F38E |  | slots `v f` -> `v` |  | title+0x4d02470 |
| 53DA6DDBC0DADAA4 |  | slots `v v` -> `v` |  | title+0x4d024d0 |
| D428C97CC219B340 |  | slots `v` -> `v` |  | title+0x4d02530 |
| E3C343F66DED7D96 |  | slots `v v` -> `v` |  | title+0x4d02590 |
| 75D7EF05B2C9D30B |  | slots `v` -> `v` |  | title+0x4d025f0 |
| B228F1A9A107367F |  | slots `v` -> `v` |  | title+0x4d02650 |
| EF69383F9A5F5FEC |  | slots `v v` -> `v` |  | title+0x4d026b0 |
| C8A929793818F6BF |  | slots `v v` -> `v` |  | title+0x4d02710 |
| B6FFECAB2549FE11 |  | slots `-` -> `f` |  | title+0x4d02770 |
| 7E150FA21ADC5E1F |  | slots `v v` -> `v` |  | title+0x4d027b0 |
| D48FDE10275D4C71 |  | slots `v v v v` -> `v` |  | title+0x4d02820 |
| 16DA34BADFD445EB |  | slots `v v v` -> `v` |  | title+0x4d028c0 |
| C6DF776D9053B4A3 |  | slots `v v v v` -> `v` |  | title+0x4d02930 |
| 74B68D0A64C21EB3 |  | slots `v v v` -> `v` |  | title+0x4d029d0 |
| B58652BD3DB0AEAE |  | slots `x32 ? ? ? v x32 ? ? ? v` -> `v` |  | title+0x4d02a40 |
| 28BFE725421EEFC9 |  | slots `x32 ? ? ? v v` -> `v` |  | title+0x4d02ae0 |
| 94B7B94C14707DBF |  | slots `f v v` -> `v` |  | title+0x4d02b50 |
