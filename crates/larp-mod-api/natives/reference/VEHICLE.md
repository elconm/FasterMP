# VEHICLE

| hash | name | signature | status | notes |
|---|---|---|---|---|
| F8D9720AB9633C40 | _ADD_MOD_ITEM_TO_VEHICLE | void _ADD_MOD_ITEM_TO_VEHICLE(Vehicle vehicle, uint32_t item) | ours | title+0x4A7E390 -> worker +0x4ABE000. Reads a vehicle guid and a fitted item key and queues the item on the vehicle's mod component, in place of the item in its slot. Returns nothing: only a read of the fitted items shows whether it took. Live 1.0.2.1 (docs/vehicle-paint-sync.md): one paint item on a stopped, empty car with a matching kit read back changed. FasterMP checks each item's slot in the local catalog first and writes only to stopped, empty cars. Live build 192: car.fit fitted a 156-item police '19 Buffalo build on the driver's own stopped car with the driver in it, and the look changed at once. |
| 6641A3E95C5A9BCF | _APPLY_VEHICLE_PRESET_BY_HASH | void _APPLY_VEHICLE_PRESET_BY_HASH(Vehicle vehicle, uint32_t preset) | ours | Live 192, driver in own stopped car: with a preset of the model it changes the kit and the preset reads back, and the number of fitted items stays the same. Bison 1800 0x2f56bea2: kit b15d46ff -> 70612be3 (sheriff truck, no rear bumper). coquette4 0xa5088879: kit c5d61e8b -> 40aaa8f5 (Capri police car, black). Tempesta 0x1f500350: kit c26db349 -> badbdc96 (body not drawn). A spec hash is not a preset: 0x70612be3 (joaat bison1800_police_spec) read back preset 0x7e01062a and gave another stock look. title+0x4A7E950 -> worker +0x4ABD8E0 (IDA on 1.0.2.1). Reads a vehicle guid and a 32-bit preset hash, then sets the mod component's kit (+0x2E0) and preset (+0x2E4), removes the items the preset lacks and fits its items. FasterMP does not call it: no catalog check for a preset hash is known yet, so remote looks never drive it. |
| A5E49BD65F5BDBAF | ARE_ANY_VEHICLE_SEATS_FREE | bool ARE_ANY_VEHICLE_SEATS_FREE(Vehicle p0, bool p1) | db | title+0x4a7ebf0 |
| 5D6E3ED8190FB1A0 |  | slots `v` -> `q` |  | title+0x4a7ec60 |
| 4563A26F481C4259 |  | slots `v` -> `q` |  | title+0x4a7ecc0 |
| 4544C83986B3008B |  | slots `i f i` -> `-` |  | title+0x4a7ed20 |
| 61CD95DFD9F4170F | BRING_VEHICLE_TO_HALT | void BRING_VEHICLE_TO_HALT(Vehicle p0, float p1, int p2, bool p3, bool p4) | db | title+0x4a7f340 |
| 2BAF357063FBEB02 |  | slots `v` -> `-` |  | title+0x4a7f3b0 |
| 1DAF9AF03C1C9880 |  | slots `v q` -> `-` |  | title+0x4a7f410 |
| 17BBFE4ACBF7D4FB |  | slots `v` -> `q` |  | title+0x4a7f470 |
| 0BE9ACFC940DE496 |  | slots `v` -> `q` |  | title+0x4a7f4d0 |
| 78E8893BD9BFBF72 |  | slots `v q q` -> `q` |  | title+0x4a7f530 |
| F6534AAD44D4B5D5 |  | slots `v` -> `q` |  | title+0x4a7f5a0 |
| C19A80D20BE2AE9D |  | slots `v q` -> `q` |  | title+0x4a7f600 |
| 080ED752EDC9FB6E |  | slots `q q q` -> `q` |  | title+0x4a7f670 |
| A8D6909BDF987ECD |  | slots `i` -> `q` |  | title+0x4a7f6f0 |
| D7FA81D97726E299 |  | slots `i q i` -> `q` |  | title+0x4a7f750 |
| EFD6DB54B79843AA |  | slots `v` -> `-` |  | title+0x4a7f7b0 |
| CB47A028930DA6E8 |  | slots `i` -> `-` |  | title+0x4a7f810 |
| BFF4BED033D87F63 |  | slots `v i` -> `-` |  | title+0x4a7f860 |
| C94FBBCAD4B9A1F2 |  | slots `v i` -> `-` |  | title+0x4a7f8c0 |
| 3210EACB106ACAB4 |  | slots `-` -> `-` |  | title+0x4a7f920 |
| 573F8825B35ADF1C |  | slots `v i` -> `-` |  | title+0x4a7f960 |
| BF4D48DAFE1A0EC1 |  | slots `v` -> `-` |  | title+0x4a7f9c0 |
| 07D64BA4BED55C55 |  | slots `v` -> `-` |  | title+0x4a7fa20 |
| 1C20467F01ED5D89 |  | slots `v i i` -> `-` |  | title+0x4a7fa80 |
| 8220BB95272A44A8 |  | slots `-` -> `-` |  | title+0x4a7faf0 |
| 7DA10FE89C13A666 |  | slots `v i i i` -> `-` |  | title+0x4a7fb30 |
| EDDCDDDD92A5C845 |  | slots `-` -> `-` |  | title+0x4a7fb90 |
| D7D7C7A6864E6652 | CLEAR_VEHICLE_EXCLUSIVE_DRIVERS | void CLEAR_VEHICLE_EXCLUSIVE_DRIVERS(Vehicle vehicle) | untested | title+0x4A7FCE0 -> 0x4ABB750 -> CVehicleSeatManager::ClearExclusiveDrivers (0x4119BC0). Clears both exclusive-driver slots at [seat_mgr + 0xF30] so normal driver entry works again. Identified from GotTwoApples passenger-models research. |
| 3CED96829F482E23 | _GET_TRAIN_CARRIAGE_TRAILER_NUMBER | int _GET_TRAIN_CARRIAGE_TRAILER_NUMBER(Vehicle p0) | db | title+0x4a80060 |
| E964952958DEF7B3 | CREATE_VEHICLE | Any CREATE_VEHICLE(Any s0, Any s1, Any s2, Any s3, Any s4, Any s5, Any s6, Any s7, Any s8, Any s9, Any s10, Any s11, Any s12, Any s13) | ours | title+0x4A80260. Takes a 60h-byte creation struct by value in slots 0-11 (+0 model, +8 int flag, +20h position x,y,z, +30h heading in radians, bools from +38h), then slot 12 (u64) and 13 (u32). Checks the model's type is 5 (vehicle). Asynchronous like CREATE_PED (found after with GET_CLOSEST_VEHICLE by place and model), and refused the same way for a script class that may not own entities. FasterMP builds the struct as: +0 model, +18h 0xffffffff00000000, +20h pos, +30h heading (radians), +38h 0xffffffff00010000. |
| 7A0E80085CEDF5EC | DELETE_ALL_TRAINS | void DELETE_ALL_TRAINS() | db | title+0x4a804a0 |
| F8174A8FF2C9CF04 | DELETE_MISSION_TRAIN | void DELETE_MISSION_TRAIN(Any p0) | db | title+0x4a804e0 |
| 73B58F071DF56F62 | DELETE_VEHICLE | void DELETE_VEHICLE(Any p0) | db | title+0x4a80530 |
| D4F946A12EB911A0 | SET_DISABLE_VEHICLE_ENGINE_FIRES | void SET_DISABLE_VEHICLE_ENGINE_FIRES(Vehicle p0, bool p1) | db | title+0x4a80870 |
| 5DFFE3EBA86A0418 | SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE | void SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE(Vehicle p0, bool p1) | db | title+0x4a808d0 |
| E64FB50048F67954 | SET_DISABLE_VEHICLE_PETROL_TANK_FIRES | void SET_DISABLE_VEHICLE_PETROL_TANK_FIRES(Vehicle p0, bool p1) | db | title+0x4a80930 |
| A27BA470752F9564 |  | slots `v i` -> `-` |  | title+0x4a80990 |
| 5301BE5AE8740118 |  | slots `v i` -> `-` |  | title+0x4a809f0 |
| 3DC6DBB87789B026 |  | slots `v f` -> `-` |  | title+0x4a80a50 |
| 2028E822EB5D2B44 |  | slots `v i` -> `-` |  | title+0x4a80ab0 |
| 91C88489A4B3C205 |  | slots `v i i` -> `-` |  | title+0x4a80b10 |
| FA8A33A686CE9E58 |  | slots `v` -> `q` |  | title+0x4a80b70 |
| 9CF6E8769F46145F |  | slots `-` -> `q` |  | title+0x4a80bd0 |
| E5FF2A5FBF08962C |  | slots `i i` -> `q` |  | title+0x4a80c20 |
| 038E89DC55611D55 |  | slots `v i i i` -> `q` |  | title+0x4a80c80 |
| E72C15645374D90C |  | slots `v` -> `q` |  | title+0x4a80cf0 |
| E92BFD6718D9FDC2 |  | slots `v` -> `q` |  | title+0x4a80d50 |
| 3FAFC54A40461B2E |  | slots `v q` -> `q` |  | title+0x4a80db0 |
| 1A15286F2D390FFA |  | slots `v q` -> `q` |  | title+0x4a80e20 |
| EF99580478F91280 |  | slots `v` -> `q` |  | title+0x4a80e90 |
| 668E1BDBC2DA5019 |  | slots `v i` -> `q` |  | title+0x4a80ef0 |
| 1D786AA96BCE2FAF |  | slots `v` -> `q` |  | title+0x4a80f50 |
| 8D195A833E7B9681 |  | slots `v` -> `q` |  | title+0x4a80fb0 |
| 73ECAFC5B85FCEBB |  | slots `v` -> `q` |  | title+0x4a81010 |
| 59FFCC19B9968A8C |  | slots `q q` -> `q` |  | title+0x4a81070 |
| EE98B7EB81B808CC |  | slots `q q` -> `q` |  | title+0x4a810d0 |
| E9287C410F231E23 |  | slots `v f q` -> `q` |  | title+0x4a81130 |
| 13A896288A231261 | EXPLODE_VEHICLE | void EXPLODE_VEHICLE(Vehicle vehicle, int addExplosion, bool keepDamageEntity, Entity by) | ours | Works; the blast hurts people near. Entity health then 0 and IS_ENTITY_DEAD true. |
| 696CF6284BD35199 |  | slots `q` -> `-` |  | title+0x4a81670 |
| 8D383C0A47FA2ECC |  | slots `v i q i` -> `q` |  | title+0x4a816c0 |
| 8935AEE02C9B7EE4 |  | slots `v i` -> `-` |  | title+0x4a81730 |
| AACEC5D9D51B3526 |  | slots `i q i` -> `q` |  | title+0x4a81790 |
| 8E7C399BC0AADA18 |  | slots `i` -> `-` |  | title+0x4a817f0 |
| 6C3A3CC588007F74 |  | slots `v` -> `-` |  | title+0x4a81840 |
| 480A9699F266E31D |  | slots `v i` -> `-` |  | title+0x4a818a0 |
| DC987046E61C3B9E |  | slots `v i` -> `-` |  | title+0x4a81900 |
| 9057E2A16DD88D98 |  | slots `v i` -> `-` |  | title+0x4a81960 |
| 2CC5F65D18384C09 |  | slots `v v i` -> `-` |  | title+0x4a819c0 |
| B9CC3597CC6ED20C |  | slots `v i` -> `-` |  | title+0x4a81a30 |
| 5EDFE108B19BE3E9 |  | slots `v` -> `q` |  | title+0x4a81a90 |
| 4F7A7C3A9D5F296E |  | slots `q q` -> `q` |  | title+0x4a81ae0 |
| FDD11D31045E5532 |  | slots `q i` -> `-` |  | title+0x4a81b40 |
| 9069370E191C5863 |  | slots `q q` -> `-` |  | title+0x4a81b90 |
| 6701043B76F92249 |  | slots `v q` -> `-` |  | title+0x4a81be0 |
| 60660F2A720A095E | _GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX | Any _GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX(int p0, int p1) | db | title+0x4a82370 |
| 46BF6C6691559A1D |  | slots `v i` -> `v` |  | title+0x4a823d0 |
| D809B4AB263B9F59 |  | slots `q q` -> `q` |  | title+0x4a82440 |
| C9BAE7E4AD0BA2FC | GET_CLOSEST_VEHICLE | Vehicle GET_CLOSEST_VEHICLE(Vector3 pos, float radius, uint64_t model, int flags) | ours | The guid of the nearest vehicle of model (0: any) within radius, zero if none; FasterMP passes flags 70. |
| C2FB115B1654CE7E |  | slots `v` -> `q` |  | title+0x4a82540 |
| B0FD0B996326BA85 |  | slots `v` -> `q` |  | title+0x4a82590 |
| 9C8175D8D69C4A3E | GET_DRIVER_OF_VEHICLE | Vehicle GET_DRIVER_OF_VEHICLE(Vehicle p0) | db | title+0x4a82e70 |
| 88F0FDBEF5048BA8 |  | slots `v` -> `q` |  | title+0x4a82ee0 |
| 6F01E9E1DD20E629 |  | slots `v` -> `v` |  | title+0x4a82f40 |
| C0A55E5736330E13 |  | slots `v` -> `v` |  | title+0x4a82fb0 |
| 482590AB1FA75036 |  | slots `v` -> `v` |  | title+0x4a83020 |
| 8832864DA60C0E9A | GET_VEHICLE_NUMBER_OF_PASSENGERS | int GET_VEHICLE_NUMBER_OF_PASSENGERS(Vehicle p0) | db | title+0x4a83090 |
| E0F77EF5F108143D |  | slots `v q` -> `q` |  | title+0x4a830f0 |
| 790A5E6474E3089F |  | slots `v q` -> `q` |  | title+0x4a83160 |
| E18BBEDBDDCB13CC |  | slots `v` -> `q` |  | title+0x4a831d0 |
| 516CCA3A3FB37DC3 |  | slots `v` -> `v` |  | title+0x4a83230 |
| 73F8039A431D57CB |  | slots `i` -> `v` |  | title+0x4a832a0 |
| D682BA28A7788719 |  | slots `q q i` -> `q` |  | title+0x4a83300 |
| 869C1F4818C690F1 |  | slots `v` -> `q` |  | title+0x4a83380 |
| D47F7ED518D78418 |  | slots `v` -> `f` |  | title+0x4a833e0 |
| 2C6B60F41C27E554 |  | slots `i` -> `v` |  | title+0x4a83450 |
| CF9E785D13044A44 |  | slots `i` -> `v` |  | title+0x4a834a0 |
| D5EB6B16E95E5493 |  | slots `i` -> `q` |  | title+0x4a834f0 |
| AABEA727DE03C1ED |  | slots `i` -> `q` |  | title+0x4a83540 |
| 15A1B2441A62C3A7 |  | slots `i` -> `q` |  | title+0x4a83580 |
| C61CC6A37AB3C49F |  | slots `i` -> `q` |  | title+0x4a835c0 |
| D9BCAEDBF52DD574 |  | slots `i` -> `q` |  | title+0x4a83600 |
| 898283EB3310D61C |  | slots `i` -> `q` |  | title+0x4a83660 |
| AE754FE0CAE78C11 |  | slots `-` -> `q` |  | title+0x4a836c0 |
| 5F025CB9FDEB6D7D |  | slots `v` -> `f` |  | title+0x4a83710 |
| 1AAE56AB524CF015 |  | slots `v q` -> `-` |  | title+0x4a83780 |
| E309996C4B25D9CB |  | slots `v` -> `q` |  | title+0x4a837e0 |
| EE4205B1CDCE0A87 |  | slots `v` -> `q` |  | title+0x4a83840 |
| 91C3DD274DB23C2B |  | slots `v` -> `q` |  | title+0x4a838a0 |
| BC956B2BF73179A5 |  | slots `v` -> `q` |  | title+0x4a83900 |
| 4EF42D5028285F5F |  | slots `v` -> `q` |  | title+0x4a83960 |
| D33613CFE552CF8A | _GET_IS_VEHICLE_ENGINE_RUNNING | BOOL _GET_IS_VEHICLE_ENGINE_RUNNING(Vehicle vehicle) | ours | title+0x4A839C0. Live 2026-12-08: follows SET_VEHICLE_ENGINE_ON off and on. |
| 27E7B33B0CC9215F |  | slots `v` -> `q` |  | title+0x4a83a20 |
| 55884961C95B8932 |  | slots `v` -> `q` |  | title+0x4a83a80 |
| 37092468DD860B52 |  | slots `v` -> `q` |  | title+0x4a83ae0 |
| 2FB2FA06BE5442A1 |  | slots `v` -> `q` |  | title+0x4a83b40 |
| 0F6BB7512E461A16 |  | slots `-` -> `q` | stub | title+0x4a83ba0 |
| 4696A1E656B0C1F5 | GET_LAST_DRIVEN_VEHICLE | Vehicle GET_LAST_DRIVEN_VEHICLE() | db | title+0x4a83e40 |
| 011502588BA7C4E6 | GET_LAST_PED_IN_VEHICLE_SEAT | Ped GET_LAST_PED_IN_VEHICLE_SEAT(Vehicle p0, int p1) | db | title+0x4a83ea0 |
| 4D649D5A69C1BD17 |  | slots `v i` -> `q` |  | title+0x4a83f10 |
| 67AB7A0838693A63 |  | slots `v i` -> `q` |  | title+0x4a83f70 |
| 0ED48AFE8A2DE9E3 |  | slots `q` -> `q` |  | title+0x4a83fd0 |
| C4A38EA3C3ACF553 |  | slots `i` -> `q` |  | title+0x4a84030 |
| 8CB2BC12796D1755 |  | slots `q q q i` -> `q` |  | title+0x4a84070 |
| 8110F5FB7875F2D7 |  | slots `i q` -> `q` |  | title+0x4a84100 |
| A5B2BE144B19336C |  | slots `v i` -> `q` |  | title+0x4a84160 |
| 27D6B757C9F687D8 |  | slots `i q` -> `q` |  | title+0x4a841c0 |
| FE41ADD8B7FECF66 |  | slots `i q` -> `q` |  | title+0x4a84220 |
| EA19D1F9563AA0E3 | GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS | int GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS(Vehicle p0) | db | title+0x4a84370 |
| 59D18972BBE09530 |  | slots `i q` -> `q` |  | title+0x4a843d0 |
| 0E0FD900737C79F8 |  | slots `v i q q` -> `-` |  | title+0x4a84430 |
| E51D7285C47A12D1 |  | slots `v i q` -> `-` |  | title+0x4a84490 |
| A94B764BC661FD57 |  | slots `v q` -> `-` |  | title+0x4a844f0 |
| 16622DEA083F0D14 |  | slots `v q` -> `q` |  | title+0x4a84550 |
| 2E5604C482904422 |  | slots `v q` -> `-` |  | title+0x4a845c0 |
| 4FB74118B6329EAD |  | slots `q q` -> `-` |  | title+0x4a84620 |
| 0681EF3CF8D7BDD6 |  | slots `q q` -> `-` |  | title+0x4a84670 |
| C2CD1FDE5F355294 |  | slots `q i` -> `v` |  | title+0x4a846c0 |
| 464CBA94B8F82BF2 |  | slots `q` -> `f` |  | title+0x4a84730 |
| 2A34841C4E7BC6BE |  | slots `i` -> `v` |  | title+0x4a84790 |
| EA6BBD45D8A1E164 |  | slots `i q` -> `q` |  | title+0x4a847f0 |
| 8C34ACCDBCC0A7F5 |  | slots `i q` -> `q` |  | title+0x4a84850 |
| A090BB4E508ADB54 |  | slots `v q` -> `q` |  | title+0x4a848b0 |
| 63D7BB8E3FF9C42E |  | slots `i q q` -> `q` |  | title+0x4a84920 |
| 505F442D9B201ACE |  | slots `i q` -> `q` |  | title+0x4a84980 |
| 0A701377E82B5CF3 |  | slots `v` -> `f` |  | title+0x4a849e0 |
| FDE509DAE3D96C66 |  | slots `v` -> `q` |  | title+0x4a84a50 |
| 46E82A5954F3ADAE |  | slots `v` -> `f` |  | title+0x4a84ab0 |
| CD28527820488E8B |  | slots `v f` -> `v` |  | title+0x4a84b20 |
| 480901571F47CE59 |  | slots `q q` -> `q` |  | title+0x4a84b90 |
| 44A2FA4AF7437839 |  | slots `q q` -> `q` |  | title+0x4a84c10 |
| 5480F51BCA4DD119 |  | slots `v` -> `q` |  | title+0x4a84c90 |
| D592797508A108A0 |  | slots `v i` -> `q` |  | title+0x4a84cf0 |
| ED2A9000E44053EB |  | slots `v` -> `q` |  | title+0x4a84d60 |
| A357B0379CABDC2A | _GET_NUM_CARS_FROM_TRAIN_CONFIG | Any _GET_NUM_CARS_FROM_TRAIN_CONFIG(int p0) | db | title+0x4a84dc0 |
| 187C68171888220C |  | slots `v` -> `q` |  | title+0x4a84e20 |
| 6B577B79D6CBA4DA |  | slots `v v i` -> `q` |  | title+0x4a84e80 |
| AE0CB4A1F40EDF81 |  | slots `b v` -> `q` |  | title+0x4a84ef0 |
| 8F49AC9944BF22DD | GET_PED_IN_VEHICLE_SEAT | Ped GET_PED_IN_VEHICLE_SEAT(Vehicle vehicle, int seat) | ours | Seat -1 is the driver's. |
| 6C87037D8038A882 |  | slots `v i` -> `q` |  | title+0x4a85180 |
| BA8D5AFA8221D032 |  | slots `v` -> `q` |  | title+0x4a851e0 |
| A4B340BDB0255DE6 |  | slots `v` -> `q` |  | title+0x4a85240 |
| F380A6478D1C5B1B |  | slots `v` -> `q` |  | title+0x4a852a0 |
| 63A9D53D4780C66D |  | slots `v` -> `q` |  | title+0x4a85300 |
| 5E32AF5A98E5F836 | _GET_TRAIN_CAR | Entity _GET_TRAIN_CAR(Vehicle p0) | db | title+0x4a85ee0 |
| B3246CD32F04F6C5 | GET_TRAIN_CARRIAGE | Entity GET_TRAIN_CARRIAGE(Vehicle p0, int p1) | db | title+0x4a85f50 |
| 80FEFC7717285E68 |  | slots `v` -> `v` |  | title+0x4a85fc0 |
| 5339989DC27B1523 |  | slots `i` -> `q` |  | title+0x4a86020 |
| A6C187F86AE53D5F |  | slots `v` -> `v` |  | title+0x4a86070 |
| D4D958DC886674C1 |  | slots `v i` -> `f` |  | title+0x4a860e0 |
| 81CC3E91BDEEC47A | GET_VEHICLE_BODY_HEALTH | float GET_VEHICLE_BODY_HEALTH(Vehicle vehicle) | ours | 0 to 1 here. Reads back 0.2 + 0.8 of what was set. |
| 0B586D9EFBE0BE69 |  | slots `v` -> `q` |  | title+0x4a861c0 |
| A10B60B3B7652E54 |  | slots `i q` -> `q` |  | title+0x4a86220 |
| 295D8BE7A3545C70 |  | slots `q` -> `q` |  | title+0x4a86280 |
| B9A1D69F41F0839E |  | slots `v` -> `q` |  | title+0x4a862e0 |
| 9CD285459F2C40F9 |  | slots `v q q` -> `-` |  | title+0x4a86340 |
| 08DEC77710F86AAA |  | slots `v` -> `f` |  | title+0x4a863a0 |
| 098A5D55219FEBD4 | _GET_VEHICLE_DOOR_ANGLE_RATIO | float _GET_VEHICLE_DOOR_ANGLE_RATIO(Vehicle vehicle, int door) | ours | title+0x4A86410, worker +0x4AAC040: reads the vehicle's door by index and returns its value clamped to 0..1. Sits where GET_VEHICLE_DOOR_ANGLE_RATIO would in the alphabetical block. Live 2026-12-08: 0 shut, 1 after SET_VEHICLE_DOOR_OPEN(veh, door, false, false). |
| B0DB962C379802EB | GET_VEHICLE_DOOR_LOCK_STATUS | int GET_VEHICLE_DOOR_LOCK_STATUS(Vehicle p0) | db | title+0x4a86480 |
| BE533EC3A71E2B6E |  | slots `v v` -> `q` |  | title+0x4a864e0 |
| 81289C2011ED8A5D |  | slots `v i` -> `v` |  | title+0x4a86550 |
| BC4DDF7E6F240053 | GET_VEHICLE_ENGINE_HEALTH | float GET_VEHICLE_ENGINE_HEALTH(Vehicle p0) | db | title+0x4a865d0 |
| C69FD0AC27EBDCDC |  | slots `v` -> `f` |  | title+0x4a86640 |
| 6EAD60F401AD0CBB | GET_VEHICLE_ESTIMATED_MAX_SPEED | float GET_VEHICLE_ESTIMATED_MAX_SPEED(Vehicle p0) | db | title+0x4a866b0 |
| C5FDA9F7CD48D9FF |  | slots `v` -> `q` |  | title+0x4a86720 |
| E972168150B97EF6 |  | slots `v i` -> `q` |  | title+0x4a86790 |
| B9DE77E58B70307F |  | slots `v` -> `q` |  | title+0x4a867f0 |
| 23ABD12A62A2B452 |  | slots `q` -> `q` |  | title+0x4a86850 |
| C25D404CF77FA2CD |  | slots `q` -> `q` |  | title+0x4a868a0 |
| B64AF11F02C23FA3 |  | slots `v` -> `q` |  | title+0x4a86900 |
| 9226881282A84EA0 |  | slots `q` -> `q` |  | title+0x4a86960 |
| 71BAF6DA5F71A88F |  | slots `q q q` -> `q` |  | title+0x4a869b0 |
| F5794C05D9290ABC |  | slots `v` -> `q` |  | title+0x4a86a10 |
| 925CCED065F1D275 |  | slots `q` -> `q` |  | title+0x4a86a70 |
| 7279FD16F3057A70 |  | slots `q` -> `q` |  | title+0x4a86ac0 |
| 8EA42ED715E314E3 |  | slots `q` -> `q` |  | title+0x4a86b20 |
| 40A1B1F0CA052032 |  | slots `i` -> `q` |  | title+0x4a86b80 |
| 49332DB0E89E355E |  | slots `v i` -> `q` |  | title+0x4a86be0 |
| AC7E989CA0303B7A |  | slots `i` -> `q` |  | title+0x4a86c40 |
| 745232A5EAF4CDBF |  | slots `i` -> `q` |  | title+0x4a86ca0 |
| 00C5E83C65A878C9 | GET_VEHICLE_MODEL_NUMBER_OF_SEATS | int GET_VEHICLE_MODEL_NUMBER_OF_SEATS(Any p0) | db | title+0x4a86cf0 |
| C08ADF8833F50C7F |  | slots `i i q` -> `q` |  | title+0x4a86d50 |
| A81D93C14400F82A |  | slots `i` -> `q` |  | title+0x4a86db0 |
| 987CB4E695EEC1BF |  | slots `v` -> `q` |  | title+0x4a86e10 |
| 1A7C08EC2F2AD549 |  | slots `v v` -> `q` |  | title+0x4a86e70 |
| 1721E2C44D50D142 |  | slots `v i` -> `f` |  | title+0x4a86ee0 |
| 67DBA2EBEC606795 |  | slots `v` -> `f` |  | title+0x4a86f50 |
| 9D3825FF88C2ACF0 |  | slots `v q q` -> `-` |  | title+0x4a86fc0 |
| 92AF6741E1A564CA | GET_VEHICLE_PETROL_TANK_HEALTH | float GET_VEHICLE_PETROL_TANK_HEALTH(Vehicle p0) | db | title+0x4a87020 |
| 326D86CE4371B078 |  | slots `v` -> `q` |  | title+0x4a87090 |
| B5F440FBEDEBC47E |  | slots `i` -> `q` |  | title+0x4a870f0 |
| 44C7D18B3358FD04 |  | slots `v` -> `f` |  | title+0x4a87160 |
| 4A445400B6B64704 |  | slots `v q` -> `q` |  | title+0x4a871d0 |
| 613CF8BE307985DC | GET_VEHICLE_TRAILER_VEHICLE | bool GET_VEHICLE_TRAILER_VEHICLE(Vehicle p0, Any p1) | db | title+0x4a87240 |
| 04A118052839F2CC |  | slots `v` -> `q` |  | title+0x4a872b0 |
| 6BC62C6CCDC75E99 |  | slots `v` -> `f` |  | title+0x4a87310 |
| A1E703CED8FE2FE2 | HAS_INSTANT_FILL_VEHICLE_POPULATION_FINISHED | bool HAS_INSTANT_FILL_VEHICLE_POPULATION_FINISHED() | db | title+0x4a88060 |
| DE48D6CE4243AB4E |  | slots `v` -> `q` |  | title+0x4a880b0 |
| FC9D0AD97D30A03C |  | slots `v i` -> `q` |  | title+0x4a88110 |
| CAC43A3DF62352DD |  | slots `v` -> `q` |  | title+0x4a88170 |
| 2AF6DFA142C3B5D1 | _HAS_TRAIN_LOADED | bool _HAS_TRAIN_LOADED(Vehicle p0) | db | title+0x4a88370 |
| B436EC3746CA0CEA | HAS_VEHICLE_ASSET_LOADED | bool HAS_VEHICLE_ASSET_LOADED(Any p0) | db | title+0x4a883d0 |
| B82FF7B0B35A7223 |  | slots `q q v i i` -> `q` |  | title+0x4a88430 |
| 13D369A3CA56FC2B |  | slots `v` -> `q` |  | title+0x4a884d0 |
| B242861C8F623782 |  | slots `v q` -> `q` |  | title+0x4a88530 |
| CFD94ED0E00FF24B | INSTANTLY_FILL_VEHICLE_POPULATION | void INSTANTLY_FILL_VEHICLE_POPULATION() | db | title+0x4a88660 |
| A2E21E7BB392A436 |  | slots `i` -> `q` |  | title+0x4a886a0 |
| 22DE892D5313DC2E |  | slots `v` -> `q` |  | title+0x4a88700 |
| 07B4887FF02E094C |  | slots `v` -> `q` |  | title+0x4a88760 |
| 3C606152DC93FBC2 |  | slots `v` -> `q` |  | title+0x4a887c0 |
| 8753EB13DE77F4FC |  | slots `v` -> `q` |  | title+0x4a88820 |
| BA26F0546829725B |  | slots `v` -> `q` |  | title+0x4a88880 |
| 7B709051A1569264 |  | slots `v` -> `q` |  | title+0x4a888e0 |
| 3B8DE6D73078E050 |  | slots `v` -> `q` |  | title+0x4a88940 |
| 9189233313C710AC |  | slots `v` -> `q` |  | title+0x4a889a0 |
| 4F69C0F97CCD0A35 |  | slots `v` -> `q` |  | title+0x4a88a00 |
| 89DD2F14CF2794D4 | _IS_BOAT_GROUNDED | bool _IS_BOAT_GROUNDED(Vehicle p0, float p1, float p2) | db | title+0x4a88a60 |
| 6CD4873A6CEDFAC5 |  | slots `v` -> `q` |  | title+0x4a88ad0 |
| 6740619AD7787698 |  | slots `v` -> `q` |  | title+0x4a88b30 |
| C981A23D29869D65 |  | slots `v i` -> `q` |  | title+0x4a88b90 |
| 15E60C8CAACBDB32 |  | slots `i` -> `q` |  | title+0x4a88bf0 |
| 4CA90C91B5999C20 |  | slots `v` -> `q` |  | title+0x4a88c50 |
| 1248DF544D54C642 |  | slots `v v` -> `q` |  | title+0x4a88ca0 |
| 0B5C14A87F22334D | IS_ENTRY_POINT_FOR_SEAT_CLEAR | bool IS_ENTRY_POINT_FOR_SEAT_CLEAR(Vehicle p0, Vector3 p1, int p2, int p3, int p4) | db | title+0x4a88d10 |
| 3E044C412BDF60C5 |  | slots `-` -> `q` |  | title+0x4a88dc0 |
| 338BA50A44ED0EE7 |  | slots `q q` -> `q` |  | title+0x4a88e10 |
| 0EDAF24C4F42011D |  | slots `v` -> `q` |  | title+0x4a88e90 |
| 573F05454566636A |  | slots `v i i i` -> `q` |  | title+0x4a88ef0 |
| 7C9005E835A5EA6D |  | slots `i` -> `q` |  | title+0x4a88f70 |
| B3E191FB51F0E95F |  | slots `v` -> `q` |  | title+0x4a88fb0 |
| 1A222320871FDED3 |  | slots `v` -> `q` |  | title+0x4a89010 |
| 2A3EF9B7C56C783A |  | slots `v i` -> `q` |  | title+0x4a89070 |
| 6926DC255AACE5BE |  | slots `i` -> `q` |  | title+0x4a890d0 |
| 6A3A984C13B3B0E7 |  | slots `v` -> `q` |  | title+0x4a89130 |
| EADD6B39D749F8B8 |  | slots `v i q` -> `q` |  | title+0x4a89190 |
| E540D30EBBB22BDE |  | slots `v i` -> `q` |  | title+0x4a891e0 |
| A48BC4EA86630383 | IS_THIS_MODEL_A_BOAT | bool IS_THIS_MODEL_A_BOAT(Any p0) | db | title+0x4a897e0 |
| 53852E42645E00E9 | IS_THIS_MODEL_A_CAR | bool IS_THIS_MODEL_A_CAR(uint64_t model) | ours | title+0x4A89840. True when the 64-bit model is a car. Alphabetical between IS_THIS_MODEL_A_BOAT and IS_THIS_MODEL_A_TRAIN. Checked live 2026-12-11 (seasparrow heli, dodo plane, bombora boat, default car). |
| 6241EB3F464A92E9 | IS_THIS_MODEL_A_HELI | bool IS_THIS_MODEL_A_HELI(uint64_t model) | ours | title+0x4A898A0. True when the 64-bit model is a helicopter. Alphabetical between IS_THIS_MODEL_A_BOAT and IS_THIS_MODEL_A_TRAIN. Checked live 2026-12-11 (seasparrow heli, dodo plane, bombora boat, default car). |
| B9874E62FB539C94 | IS_THIS_MODEL_A_JETSKI | bool IS_THIS_MODEL_A_JETSKI(uint64_t model) | ours | title+0x4A89900. True when the 64-bit model is a jetski (IS_THIS_MODEL_A_BOAT is true for jetskis too). Alphabetical between IS_THIS_MODEL_A_HELI and IS_THIS_MODEL_A_PLANE. Checked live 2026-12-11 (seashark true, dodo false). |
| 535078529427C5E3 | IS_THIS_MODEL_A_PLANE | bool IS_THIS_MODEL_A_PLANE(uint64_t model) | ours | title+0x4A89960. True when the 64-bit model is a plane. Alphabetical between IS_THIS_MODEL_A_BOAT and IS_THIS_MODEL_A_TRAIN. Checked live 2026-12-11 (seasparrow heli, dodo plane, bombora boat, default car). |
| EAFCEB0E8164EABF |  | slots `q` -> `q` |  | title+0x4a899c0 |
| 3E120E8B03F73707 | IS_THIS_MODEL_A_TRAIN | bool IS_THIS_MODEL_A_TRAIN(Any p0) | db | title+0x4a89a20 |
| 1595C752D7F33290 |  | slots `v` -> `q` |  | title+0x4a89a80 |
| 8E42F445123DFA25 |  | slots `v i` -> `q` |  | title+0x4a89ae0 |
| 0FD8AD026B6D9320 |  | slots `v` -> `q` |  | title+0x4a89b40 |
| F09D8C864792D64E | IS_VEHICLE_DRIVEABLE | bool IS_VEHICLE_DRIVEABLE(Vehicle p0, bool p1, bool p2) | db | title+0x4a89b90 |
| 4393C2F18484220C |  | slots `v i` -> `q` |  | title+0x4a89c00 |
| BADBA0A62170658B |  | slots `v` -> `q` |  | title+0x4a89c70 |
| F6EEA69D3C3FC26A |  | slots `v` -> `q` |  | title+0x4a89cd0 |
| CF8C9C9D77880E7A |  | slots `v v` -> `q` |  | title+0x4a89d30 |
| C427798F0A4DD78D |  | slots `v` -> `q` |  | title+0x4a89da0 |
| 9A0C5429826FCC3C |  | slots `v` -> `q` |  | title+0x4a89e00 |
| FC25F193BFBAD843 | _IS_VEHICLE_BROUGHT_TO_HALT | bool _IS_VEHICLE_BROUGHT_TO_HALT(Vehicle p0) | db | title+0x4a89e60 |
| 3C78FFBE0EB10A9B |  | slots `v` -> `q` |  | title+0x4a89ec0 |
| FD52CBFD168644A9 | _IS_VEHICLE_DOOR_BROKEN | bool _IS_VEHICLE_DOOR_BROKEN(Vehicle p0, int p1) | db | title+0x4a89f20 |
| 1CCF9BB8A9653CFA |  | slots `v i` -> `q` |  | title+0x4a89f80 |
| C3856EF8851E6EEB | IS_VEHICLE_DOOR_FULLY_OPEN | bool IS_VEHICLE_DOOR_FULLY_OPEN(Vehicle p0, int p1) | db | title+0x4a89fe0 |
| DAE82BAE3137EEBD |  | slots `v i` -> `q` |  | title+0x4a8a040 |
| 065EEE33E7F82B83 |  | slots `v` -> `q` |  | title+0x4a8a0a0 |
| 070E39257F4E0EF0 |  | slots `v` -> `q` |  | title+0x4a8a100 |
| 2BDACD959D4223F0 |  | slots `v` -> `q` |  | title+0x4a8a160 |
| 219079AB3CB207EC |  | slots `v` -> `q` |  | title+0x4a8a1c0 |
| 03F9F3B7C0AFD657 | IS_VEHICLE_IN_BURNOUT | bool IS_VEHICLE_IN_BURNOUT(Vehicle p0) | db | title+0x4a8a220 |
| 72108D977846C5D0 |  | slots `v i` -> `q` |  | title+0x4a8a280 |
| 385DDBAAFFBA5AB1 | IS_VEHICLE_MODEL | bool IS_VEHICLE_MODEL(Vehicle p0, Any p1) | db | title+0x4a8a2f0 |
| C6283BF84E39FF5B |  | slots `v` -> `q` |  | title+0x4a8a360 |
| 9C80E5122448EE26 |  | slots `v` -> `q` |  | title+0x4a8a3c0 |
| D69AB11FF2A2EE6A | IS_VEHICLE_ON_ALL_WHEELS | bool IS_VEHICLE_ON_ALL_WHEELS(Vehicle p0) | db | title+0x4a8a420 |
| 698DDFF64BCF35EE |  | slots `v` -> `q` |  | title+0x4a8a480 |
| 68495DFA15517D68 |  | slots `q i` -> `q` |  | title+0x4a8a4e0 |
| 2A7DC0588CE58015 |  | slots `v` -> `q` |  | title+0x4a8a540 |
| D6AEBF3B054E328C |  | slots `q i` -> `q` |  | title+0x4a8a5a0 |
| E8C4A6C5DC9806C9 |  | slots `v` -> `q` |  | title+0x4a8a600 |
| A6F550B006AEC831 |  | slots `v` -> `q` |  | title+0x4a8a660 |
| 75184D8663916D1F |  | slots `v` -> `q` |  | title+0x4a8a6c0 |
| 355B131B1FAD3E4E | IS_VEHICLE_SEAT_FREE | bool IS_VEHICLE_SEAT_FREE(Vehicle p0, int p1) | db | title+0x4a8a720 |
| C32047AEEAF9E21B | IS_VEHICLE_SIREN_AUDIO_ON | bool IS_VEHICLE_SIREN_AUDIO_ON(Vehicle vehicle) | untested | Inferred by the Kerosene team (https://kerosene.gg/research/vehicles/sirens/). The VEHICLE catalog matches the slots. Whether this reports sound independently of the lights needs an in-game check. |
| 2BD8340A7E0612F6 | IS_VEHICLE_SIREN_ON | bool IS_VEHICLE_SIREN_ON(Vehicle vehicle) | ours | title+0x4A8A7E0 -> worker +0x4AA6E70 (IDA on 1.0.2.1). True while the vehicle's emergency lights are on. Tested in the game: it follows the lights, not the sound (it read 0 while only the sound ran). |
| 72A056E47F0055EC |  | slots `v` -> `q` |  | title+0x4a8a840 |
| 14E9193CDDCCA2CF |  | slots `v` -> `q` |  | title+0x4a8a8a0 |
| A6F8F9EADD35F464 |  | slots `v` -> `q` |  | title+0x4a8a900 |
| 8CECADBE873CCEE5 | IS_VEHICLE_STOPPED | bool IS_VEHICLE_STOPPED(Vehicle p0) | db | title+0x4a8a960 |
| 7A7FC329F4A12926 |  | slots `v` -> `q` |  | title+0x4a8a9c0 |
| 6C6AFC3AE54568AC | IS_VEHICLE_STUCK_TIMER_UP | bool IS_VEHICLE_STUCK_TIMER_UP(Vehicle p0, int p1, int p2) | db | title+0x4a8aa20 |
| 8153E3B13D5ED0D2 |  | slots `v` -> `q` |  | title+0x4a8aa90 |
| 0522993D57192214 |  | slots `v i i` -> `q` |  | title+0x4a8aaf0 |
| D1B461FC37233075 |  | slots `v q` -> `q` |  | title+0x4a8ab60 |
| C1FA4ED3F186EF59 | IS_VEHICLE_WINDOW_INTACT | bool IS_VEHICLE_WINDOW_INTACT(Vehicle p0, int p1) | db | title+0x4a8abd0 |
| 8B353295CA526C73 | MODIFY_VEHICLE_TOP_SPEED | void MODIFY_VEHICLE_TOP_SPEED(Vehicle vehicle, float percent) | ours | title+0x4A8BE20. Top speed of that one car as a relative percent, the game using 1 + 0.01 * percent: -50 took one car from 140 to 89 km/h, and 0 put it back. It holds after one call (a whole 25 s run), and it is a set, not an add: the same number again changes nothing. |
| B6BD7F776A5B4AEC |  | slots `v i` -> `-` |  | title+0x4a8be80 |
| BAF45734DD937C4E | _REMOVE_MOD_ITEM_FROM_VEHICLE | void _REMOVE_MOD_ITEM_FROM_VEHICLE(Vehicle vehicle, uint32_t item) | untested | title+0x4A8CF40 -> worker +0x4AA5360 (IDA on 1.0.2.1). Reads a vehicle guid and a fitted item key and takes the item off the mod component. Returns nothing. car.fit calls it for its remove list, before adding; not yet checked in the game on its own. |
| A4C70A527775B198 | REMOVE_VEHICLE_ASSET | void REMOVE_VEHICLE_ASSET(Any p0) | db | title+0x4a8d110 |
| BCFFB9AACDAD9EAE |  | slots `i` -> `-` |  | title+0x4a8d160 |
| 4AF6ED37F0E84EF1 |  | slots `i` -> `q` |  | title+0x4a8d1b0 |
| 52D51748927C61DD |  | slots `v` -> `-` |  | title+0x4a8d210 |
| 90DCE48DDC4A0657 |  | slots `v` -> `-` |  | title+0x4a8d270 |
| EA0D220E8BA0EA5D | REMOVE_VEHICLE_WINDOW | void REMOVE_VEHICLE_WINDOW(Vehicle p0, int p1) | db | title+0x4a8d2d0 |
| AFF59058E3078CB7 |  | slots `i` -> `-` |  | title+0x4a8d330 |
| B9F054C57E5EA7EE | REQUEST_VEHICLE_ASSET | void REQUEST_VEHICLE_ASSET(Any p0, int p1) | db | title+0x4a8d640 |
| 742DDCA87B47E108 | REQUEST_VEHICLE_HIGH_DETAIL_MODEL | void REQUEST_VEHICLE_HIGH_DETAIL_MODEL(Vehicle p0) | db | title+0x4a8d690 |
| ABC5EDE96572F653 |  | slots `q` -> `q` |  | title+0x4a8d6f0 |
| 70827749DCD674B9 | RESET_VEHICLE_STUCK_TIMER | void RESET_VEHICLE_STUCK_TIMER(Vehicle p0, int p1) | db | title+0x4a8d900 |
| 2D591A002FDD2F1D |  | slots `v i` -> `-` |  | title+0x4a8d960 |
| 0FFFB09603F21411 |  | slots `-` -> `-` |  | title+0x4a8d9c0 |
| 14E5F2782BB15189 |  | slots `v i b` -> `q` |  | title+0x4a8da00 |
| 295C2A6C00FD3840 |  | slots `v i` -> `-` |  | title+0x4a8da70 |
| 96BAA334B9DDFC73 |  | slots `v` -> `-` |  | title+0x4a8dad0 |
| DA11EA31D6B94BA3 |  | slots `v i` -> `-` |  | title+0x4a8db30 |
| DA34BB10F77B476C |  | slots `b q i` -> `q` |  | title+0x4a8db90 |
| 13BA7A0C119878CD |  | slots `v v f f` -> `-` |  | title+0x4a8dbf0 |
| 266536A8D986F4B2 |  | slots `q` -> `-` |  | title+0x4a8dc60 |
| E92A63AAFC1B8176 |  | slots `b i` -> `-` |  | title+0x4a8dd10 |
| 2B88CDD863B13AF6 |  | slots `v i` -> `-` |  | title+0x4a8dd60 |
| 15A8D414E7A35DC4 |  | slots `v f` -> `-` |  | title+0x4a8ddc0 |
| 62AF3F33444ECB04 | SET_ALL_VEHICLE_GENERATORS_ACTIVE_IN_AREA | void SET_ALL_VEHICLE_GENERATORS_ACTIVE_IN_AREA(Vehicle p0, Entity p1, bool p2, Any p3) | db | title+0x4a8de20 |
| 72BB4D8B509D51E6 |  | slots `i i ? i` -> `-` |  | title+0x4a8de90 |
| 0F2D2B4ABDB00346 | _SET_ALL_VEHICLE_GENERATORS_DISABLED_FOR_VOLUME | void _SET_ALL_VEHICLE_GENERATORS_DISABLED_FOR_VOLUME(int p0, bool p1, bool p2) | db | title+0x4a8def0 |
| 775FD3DBC2A69191 | SET_ALL_VEHICLE_GENERATORS_ACTIVE | void SET_ALL_VEHICLE_GENERATORS_ACTIVE() | db | title+0x4a8df50 |
| 12821C6072CDCF5F | SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT | void SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT(Vehicle p0, bool p1) | db | title+0x4a8dff0 |
| 230E8BDB5C8E9588 |  | slots `v i i` -> `-` |  | title+0x4a8e050 |
| AA47986C76046EAA |  | slots `v i` -> `-` |  | title+0x4a8e0b0 |
| 9329D1192BF3BB2D |  | slots `v i` -> `-` |  | title+0x4a8e110 |
| FA3FF61B2CBDA50C |  | slots `f` -> `-` |  | title+0x4a8e170 |
| FA46D9A65154FBB0 | SET_BOAT_ANCHOR | void SET_BOAT_ANCHOR(Vehicle p0, bool p1) | db | title+0x4a8e620 |
| C680D1B468E61AB3 |  | slots `v i` -> `-` |  | title+0x4a8e680 |
| 5CFCF7E3AD0088ED |  | slots `v i` -> `-` |  | title+0x4a8e6e0 |
| AAF295601CD9EACD | SET_BOAT_LOW_LOD_ANCHOR_DISTANCE | void SET_BOAT_LOW_LOD_ANCHOR_DISTANCE(Vehicle p0, float p1) | db | title+0x4a8e740 |
| FA65C858D7988E0C | SET_BOAT_REMAINS_ANCHORED_WHILE_PLAYER_IS_DRIVER | void SET_BOAT_REMAINS_ANCHORED_WHILE_PLAYER_IS_DRIVER(Vehicle p0, bool p1, bool p2) | db | title+0x4a8e7a0 |
| 5FEE15E29D592CE8 | SET_BOAT_SINKS_WHEN_WRECKED | void SET_BOAT_SINKS_WHEN_WRECKED(Vehicle p0, bool p1) | db | title+0x4a8e810 |
| 72311B09CC69CACF |  | slots `f` -> `-` |  | title+0x4a8e870 |
| 12BF570B582320B2 | SET_CAN_ADJUST_GROUND_CLEARANCE | void SET_CAN_ADJUST_GROUND_CLEARANCE(Vehicle p0, bool p1) | db | title+0x4a8e8c0 |
| CFFBC2925714DF35 |  | slots `v i` -> `-` |  | title+0x4a8e920 |
| 83EC5DAEB55542D8 |  | slots `v i` -> `-` |  | title+0x4a8e980 |
| D1CDEF5332C972AB |  | slots `v i i` -> `-` |  | title+0x4a8e9e0 |
| 962F0852091C2C77 | _SET_CARGO_COMPARTMENT_OPEN | void _SET_CARGO_COMPARTMENT_OPEN(Vehicle p0, bool p1, bool p2, int p3) | db | title+0x4a8ea40 |
| 46E0930180CA6E6F |  | slots `v` -> `-` |  | title+0x4a8eab0 |
| 558F3B7015323155 |  | slots `i i` -> `-` |  | title+0x4a8eb10 |
| 178990082BD779FC | SET_DISABLE_RANDOM_TRAINS_THIS_FRAME | void SET_DISABLE_RANDOM_TRAINS_THIS_FRAME(Any p0) | stub | title+0x4a8efb0 |
| 2646BDFDE8E92878 | SET_DISABLE_SUPERDUMMY | void SET_DISABLE_SUPERDUMMY(Vehicle p0, bool p1) | db | title+0x4a8eff0 |
| 36FC48F69C23E0DD | SET_DONT_ALLOW_PLAYER_TO_ENTER_VEHICLE_IF_LOCKED_FOR_PLAYER | void SET_DONT_ALLOW_PLAYER_TO_ENTER_VEHICLE_IF_LOCKED_FOR_PLAYER(Vehicle p0, bool p1) | db | title+0x4a8f050 |
| 4B9F42360C260690 |  | slots `i` -> `-` |  | title+0x4a8f0b0 |
| BDD07FB3F7E04629 | SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF | void SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF(Vehicle p0, int p1, bool p2) | db | title+0x4a8f100 |
| 93B934401587D3FF |  | slots `v i i` -> `-` |  | title+0x4a8f160 |
| 6B7AB5B6B0A7B729 |  | slots `q q i i` -> `-` |  | title+0x4a8f1c0 |
| 545A532061BB3115 |  | slots `v f` -> `-` |  | title+0x4a8f240 |
| E692876F0EBD24C2 |  | slots `v f` -> `-` |  | title+0x4a8f2a0 |
| 2476D3254738006C |  | slots `v x2` -> `-` |  | title+0x4a8f300 |
| 23E82748BCEE97B8 | _SET_EMERGENCY_VEHICLE_SIREN_STATE | void _SET_EMERGENCY_VEHICLE_SIREN_STATE(Vehicle vehicle, int state, int p2, int p3) | ours | title+0x4A8F360 -> worker +0x4AA26A0 (IDA on 1.0.2.1). Sets the emergency light pattern, state 0 (off) to 5. GotTwoApples calls the worker with (state, 0, 0); a lightbar fitted after the state was set can reset it. Tested in the game: states 1 to 5 each switch the emergency lights on, also with nobody in the car, and make no sound; the siren sound comes only from the game's own siren button. State 0 turns the lights off and leaves a sound the button started. |
| FA465116B7A4FA10 |  | slots `v i` -> `-` |  | title+0x4a8f3c0 |
| 20D901CF8C0E1B09 | SET_ENABLE_VEHICLE_SLIPSTREAMING | void SET_ENABLE_VEHICLE_SLIPSTREAMING(bool p0) | db | title+0x4a8f420 |
| E1E235938071D4EC | SET_FORCE_VEHICLE_ENGINE_DAMAGE_BY_BULLET | void SET_FORCE_VEHICLE_ENGINE_DAMAGE_BY_BULLET(Vehicle p0, bool p1) | db | title+0x4a8f7f0 |
| 2190BED3ECEB9AE7 |  | slots `v f i` -> `-` |  | title+0x4a8f850 |
| 6A27F4C73C40C1A5 |  | slots `v v` -> `-` |  | title+0x4a8f8b0 |
| 1782B2A3176DB5F1 |  | slots `v v` -> `-` |  | title+0x4a8f920 |
| A44FA5AF6C1D21B8 |  | slots `v f` -> `-` |  | title+0x4a8f990 |
| B45E11C68DBF9030 |  | slots `v i` -> `-` |  | title+0x4a8f9f0 |
| 2C292C22B1BE19CE |  | slots `i` -> `-` |  | title+0x4a8fa50 |
| CFC712C3B62452DB |  | slots `i` -> `-` |  | title+0x4a8faa0 |
| 0E6AB09603F21411 |  | slots `f` -> `-` |  | title+0x4a8faf0 |
| 4F5D183C846CFE99 |  | slots `v i i i` -> `-` |  | title+0x4a8fb40 |
| 214452E3787C9FCD |  | slots `v i` -> `-` |  | title+0x4a8fba0 |
| EF04CB3267A60B06 | SET_HELI_BLADES_FULL_SPEED | void SET_HELI_BLADES_FULL_SPEED(Vehicle vehicle) | ours | title+0x4A8FC00. Spins a helicopter's blades up to full speed at once. Between SET_FORCE_VEHICLE_ENGINE_DAMAGE_BY_BULLET and SET_MISSION_TRAIN_AS_NO_LONGER_NEEDED in handler order. Checked live 2026-12-12: a parked heli copy's still rotor turned. |
| A8495F4E84092CC4 | SET_HELI_BLADES_SPEED | void SET_HELI_BLADES_SPEED(Vehicle vehicle, float speed) | ours | title+0x4A8FC60. Sets a helicopter's blade speed (0 to 1). Right after SET_HELI_BLADES_FULL_SPEED in handler order. Checked live 2026-12-12: 0.0 stopped a spinning rotor. |
| C29302BCC12E9057 |  | slots `v i` -> `-` |  | title+0x4a8fcc0 |
| FED1D54B28B0B6C3 |  | slots `v i` -> `-` |  | title+0x4a8fd20 |
| 4234BF4A3F9303AB |  | slots `i i` -> `-` |  | title+0x4a8fd80 |
| 5860304CCB943C5F |  | slots `q` -> `-` |  | title+0x4a8fdd0 |
| 82C5FC3BCF4C3D2F |  | slots `i i` -> `-` |  | title+0x4a8fe80 |
| 9EBFC4FFDE6EFF9F |  | slots `i` -> `-` |  | title+0x4a8fed0 |
| 76FFD428E41FDC9E |  | slots `i i` -> `-` |  | title+0x4a8ff20 |
| B720A727ED600671 |  | slots `i i` -> `-` |  | title+0x4a8ff70 |
| DC187D6CAD049810 |  | slots `i i` -> `-` |  | title+0x4a8ffc0 |
| F572D40E6E37C972 |  | slots `v i i i` -> `-` |  | title+0x4a90010 |
| 5575CDEB38C8B5A0 |  | slots `v f` -> `-` |  | title+0x4a90070 |
| 9C072E35609D58C4 |  | slots `v i` -> `-` |  | title+0x4a900d0 |
| C4988093EB9C438F |  | slots `v i` -> `-` |  | title+0x4a90130 |
| A8021EF79500BB16 |  | slots `v i` -> `-` |  | title+0x4a90190 |
| E80895E54AD301C5 |  | slots `v i` -> `-` |  | title+0x4a901f0 |
| 40522ACF0F6C96B9 |  | slots `i` -> `-` |  | title+0x4a90250 |
| 5FC35E2C773B430B |  | slots `v v` -> `-` |  | title+0x4a902a0 |
| 322DBCF7D628E999 |  | slots `v i i i i` -> `-` |  | title+0x4a90310 |
| E4DD7ADCA161102B |  | slots `v i i i i` -> `-` |  | title+0x4a90380 |
| 2FD5AD18F566B6A4 |  | slots `i b i` -> `-` |  | title+0x4a903f0 |
| 664FF060F67AC7ED |  | slots `i b i` -> `-` |  | title+0x4a90440 |
| 8534B36C6846E0EF |  | slots `i i` -> `q` |  | title+0x4a90490 |
| 13F607AA1635F0E1 |  | slots `v f` -> `-` |  | title+0x4a904f0 |
| 1B34698A7F7E8794 |  | slots `v i` -> `-` |  | title+0x4a90550 |
| 6B5AE56CDDA2D72A |  | slots `v f` -> `-` |  | title+0x4a905b0 |
| B64B641744189B7C | SET_MISSION_TRAIN_AS_NO_LONGER_NEEDED | void SET_MISSION_TRAIN_AS_NO_LONGER_NEEDED(Any p0, Any p1) | db | title+0x4a90610 |
| ADCBB200795B4854 |  | slots `v v f` -> `-` |  | title+0x4a90660 |
| 9B34CD75B2EA1B68 | _SET_VEHICLE_MUD_LEVEL | void _SET_VEHICLE_MUD_LEVEL(Vehicle p0, float p1) | db | title+0x4a906d0 |
| 9399B76927E69743 |  | slots `v i v ? ?` -> `q` |  | title+0x4a90730 |
| F8608BD96BB7A1E7 |  | slots `v f` -> `-` |  | title+0x4a907b0 |
| 7A846B2858D4E40C |  | slots `v i` -> `-` |  | title+0x4a90810 |
| E0650B81A99AC517 |  | slots `f` -> `-` |  | title+0x4a90870 |
| C729E2B501205689 | SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME | void SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float p0) | db | title+0x4a908c0 |
| B1C924780BB2BB92 | SET_RANDOM_BOATS | void SET_RANDOM_BOATS(bool p0) | db | title+0x4a90f30 |
| 817D5675EEA93911 | SET_RANDOM_TRAINS | void SET_RANDOM_TRAINS(bool p0) | db | title+0x4a90f80 |
| 6F1E15F3E06E2BBB | SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME | void SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float p0) | db | title+0x4a90fd0 |
| 92D2F165D48A28BA |  | slots `v i` -> `-` |  | title+0x4a91020 |
| ADDC96400AE6FA7A |  | slots `i i` -> `q` |  | title+0x4a91080 |
| FC851E041F21E0DA |  | slots `v x32 ? ? ? x32 ? ? ? x32` -> `q` |  | title+0x4a910e0 |
| B4856771BA4C94BC |  | slots `i i` -> `-` |  | title+0x4a91170 |
| EEDDB7D504899937 |  | slots `i i i` -> `-` |  | title+0x4a911c0 |
| 22975C2F98FC759A |  | slots `i b` -> `-` |  | title+0x4a91220 |
| 587DBD5A922CB14D |  | slots `v i` -> `-` |  | title+0x4a91270 |
| D5DF19643D726C73 |  | slots `v i` -> `-` |  | title+0x4a912d0 |
| 9E756C70052AED9B |  | slots `v i f` -> `-` |  | title+0x4a91330 |
| 96FB48A4A6113751 |  | slots `v q` -> `-` |  | title+0x4a91390 |
| FFE64C367C8FF442 |  | slots `v i` -> `-` |  | title+0x4a913f0 |
| E56DFA02B0C7B1A4 |  | slots `v i i` -> `-` |  | title+0x4a91450 |
| 9FD6C1648663E139 |  | slots `i` -> `-` |  | title+0x4a914b0 |
| 05FF605F3F8037EC |  | slots `i` -> `-` |  | title+0x4a91500 |
| 79C3A6DD968D5E7B |  | slots `v i` -> `-` |  | title+0x4a91550 |
| 2CA2B25AA4F2F072 |  | slots `v` -> `-` |  | title+0x4a915b0 |
| 169486C3FEFDE14D | SET_TRAIN_CRUISE_SPEED | void SET_TRAIN_CRUISE_SPEED(Vehicle p0, float p1) | db | title+0x4a91610 |
| 866F7F5FF81D1DE1 | _SET_TRAIN_DESTRUCTION_ENABLED | void _SET_TRAIN_DESTRUCTION_ENABLED(Vehicle p0, bool p1) | db | title+0x4a91670 |
| 0833504420459440 | SET_TRAIN_SPEED | void SET_TRAIN_SPEED(Vehicle p0, float p1) | db | title+0x4a916d0 |
| 1440C81C22EFF31E |  | slots `v i` -> `-` |  | title+0x4a91730 |
| 55E0FF6EBE7D3FC8 | _SET_TRAIN_STOPS_FOR_STATIONS | void _SET_TRAIN_STOPS_FOR_STATIONS(Vehicle p0, bool p1) | db | title+0x4a91790 |
| 99464807E038E5FF |  | slots `v f` -> `-` |  | title+0x4a917f0 |
| 26C8AB6462ED073B |  | slots `v i` -> `-` |  | title+0x4a91850 |
| 7467DC6EF5A16C74 |  | slots `v i` -> `-` |  | title+0x4a918b0 |
| A6EC0A6FABFA920B |  | slots `v i` -> `-` |  | title+0x4a91910 |
| F93F240A8AF21800 |  | slots `i i` -> `-` |  | title+0x4a91970 |
| 0598EEF1F76C2504 | SET_VEHICLE_AI_CAN_USE_EXCLUSIVE_SEATS | void SET_VEHICLE_AI_CAN_USE_EXCLUSIVE_SEATS(Vehicle p0, bool p1) | db | title+0x4a919c0 |
| 313396396BBC68B5 |  | slots `v i` -> `-` |  | title+0x4a91a20 |
| 17DF6BE4854EEE0A |  | slots `v i` -> `-` |  | title+0x4a91a80 |
| CEE10C4718B0D4AD |  | slots `v i` -> `-` |  | title+0x4a91ae0 |
| 10F7701F2CDFDC59 |  | slots `v i` -> `-` |  | title+0x4a91b40 |
| AF1B44ADE11A2AB3 |  | slots `v i` -> `-` |  | title+0x4a91ba0 |
| 330984446DA4D737 |  | slots `v i` -> `-` |  | title+0x4a91c00 |
| 957CF746EDBF17A6 | SET_VEHICLE_ALLOW_HOMING_MISSLE_LOCKON | void SET_VEHICLE_ALLOW_HOMING_MISSLE_LOCKON(Vehicle p0, bool p1) | db | title+0x4a91c60 |
| BD1954EDD1219FC6 |  | slots `v i` -> `-` |  | title+0x4a91cc0 |
| 94B68849B4AE98AD |  | slots `v i` -> `-` |  | title+0x4a91d20 |
| C8BFEBB65D78B4E6 |  | slots `v i f` -> `-` |  | title+0x4a91d80 |
| E385B1084ABE6B63 |  | slots `v i f` -> `-` |  | title+0x4a91de0 |
| E6589CA2122D5D42 |  | slots `v i` -> `-` |  | title+0x4a91e40 |
| 44910DF88ADCA835 |  | slots `v i f f` -> `-` |  | title+0x4a91ea0 |
| 2EC822AA99C53D68 |  | slots `v i i` -> `-` |  | title+0x4a91f00 |
| E326BD21AFECAB6A | SET_VEHICLE_AUTOMATICALLY_ATTACHES | void SET_VEHICLE_AUTOMATICALLY_ATTACHES(Vehicle p0, bool p1, bool p2) | db | title+0x4a91f60 |
| 0D73985FAA33551B | SET_VEHICLE_BODY_HEALTH | void SET_VEHICLE_BODY_HEALTH(Vehicle vehicle, float health) | ours | Takes 0 to 1; GET reads 0.2 + 0.8 * health. |
| 50DA6AD7E0691AF6 |  | slots `v i` -> `-` |  | title+0x4a92030 |
| A1F1DEE0AEDBD5CF |  | slots `v f` -> `-` |  | title+0x4a92090 |
| 7DC679BC88D6D0F1 |  | slots `v i` -> `-` |  | title+0x4a920f0 |
| 59D3075D3CDA5945 |  | slots `v i` -> `-` |  | title+0x4a92150 |
| 4BB523E9FADAB45F | SET_VEHICLE_CAN_BE_TARGETTED | void SET_VEHICLE_CAN_BE_TARGETTED(Vehicle p0, bool p1) | db | title+0x4a921b0 |
| 1BB2A2C634077DA9 |  | slots `v i` -> `-` |  | title+0x4a92210 |
| 17EEABE3B407ECE5 | SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED | void SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED(Vehicle p0, bool p1) | db | title+0x4a92270 |
| 4B9B99EE3A1262A6 | SET_VEHICLE_CAN_BREAK | void SET_VEHICLE_CAN_BREAK(Vehicle p0, bool p1) | db | title+0x4a922d0 |
| 62DC67671EB57C32 |  | slots `v i` -> `-` |  | title+0x4a92330 |
| BC58A442E1F84703 |  | slots `v i` -> `-` |  | title+0x4a92390 |
| 00D76C63BC94B752 |  | slots `v i` -> `-` |  | title+0x4a923f0 |
| 0FF237CD046BCD0F |  | slots `v i` -> `-` |  | title+0x4a92450 |
| 1AE2DB228675D0A9 |  | slots `v i` -> `-` |  | title+0x4a924b0 |
| 644FAD83099BCA80 |  | slots `v i` -> `-` |  | title+0x4a92510 |
| 04EAE2A0D72C38BF |  | slots `v i` -> `-` |  | title+0x4a92570 |
| 50A8695BA4DD157D |  | slots `v i` -> `-` |  | title+0x4a925d0 |
| AD41E5E73182066B | SET_VEHICLE_CHEAT_POWER_INCREASE | void SET_VEHICLE_CHEAT_POWER_INCREASE(Vehicle vehicle, float value) | ours | title+0x4A92630. Stores value on the car's control part; the game drives with 1 + value, so 0.0 is normal (a fresh car stores 0), 1.0 is double, 2.0 is triple and -0.5 is half. Tested in the game on one car, 0 to 100 km/h: no call 5.04 s, 0.0 5.03 s, 1.0 2.97 s. Called every frame, 2.0 pulled harder with the top speed unchanged. |
| 7B82813A5F4CB43F |  | slots `v i` -> `-` |  | title+0x4a92690 |
| 09BC1070B32D8BD9 |  | slots `v i` -> `-` |  | title+0x4a926f0 |
| F1A556FF345A1F7A |  | slots `v i` -> `-` |  | title+0x4a92750 |
| 10BB3CFC3250A9D5 |  | slots `v i i i i` -> `-` |  | title+0x4a927b0 |
| DD0FC4180A6C4582 |  | slots `v i` -> `-` |  | title+0x4a92830 |
| 900563B76B45FEF7 |  | slots `v f` -> `-` |  | title+0x4a92890 |
| 5500241FDEFFE663 | _SET_VEHICLE_DENSITY_MULTIPLIER_CAP | void _SET_VEHICLE_DENSITY_MULTIPLIER_CAP(float cap) | ours | title+0x4A928F0 -> 0x3109200/0x3109210. Caps ambient traffic, moving (title+0xA4A7D1C) and parked (title+0xA4A7D24), until set again: unlike the *_THIS_FRAME multipliers the game never resets it. 0 = no new ambient cars; 1 = the game's own. Checked live 2026-12-12 (both floats took 0.5, then 1.0). Found by GotTwoApples' traffic notes. |
| 48E24B3273B0167D |  | slots `f` -> `-` |  | title+0x4a92940 |
| 03D84ECC9F9C8B14 | SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME | void SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float p0) | db | title+0x4a92990 |
| 0EF09C0BCE05C4AD |  | slots `v i` -> `-` |  | title+0x4a929e0 |
| D1C9210493224FBF |  | slots `v f` -> `-` |  | title+0x4a92a40 |
| 116EA2F58A73CB9F | SET_VEHICLE_DIRT_LEVEL | void SET_VEHICLE_DIRT_LEVEL(Vehicle p0, float p1) | db | title+0x4a92aa0 |
| 4BBD850EEB898E4A |  | slots `v i` -> `-` |  | title+0x4a92b00 |
| 3D4DCE627CB666A2 |  | slots `v i` -> `-` |  | title+0x4a92b60 |
| 5E39287F699930DF | SET_VEHICLE_DOOR_BROKEN | void SET_VEHICLE_DOOR_BROKEN(Vehicle vehicle, int door, bool p2) | ours | Does nothing while SET_VEHICLE_CAN_BREAK is false. |
| 457EB1302A80EF14 | SET_VEHICLE_DOOR_CONTROL | void SET_VEHICLE_DOOR_CONTROL(Vehicle p0, int p1, int p2, float p3) | db | title+0x4a92c20 |
| F130C437FD58B580 |  | slots `v i i` -> `-` |  | title+0x4a92c80 |
| 148D253A58F70D6A |  | slots `v i i` -> `-` |  | title+0x4a92ce0 |
| 14CED5C3F9075DFD | SET_VEHICLE_DOOR_LATCHED | void SET_VEHICLE_DOOR_LATCHED(Vehicle p0, int p1, bool p2, bool p3, int p4) | db | title+0x4a92d40 |
| 039B66B0C22181AA |  | slots `v i i` -> `-` |  | title+0x4a92dc0 |
| 5B98DBEDAAF31C6D | SET_VEHICLE_DOOR_OPEN | void SET_VEHICLE_DOOR_OPEN(Vehicle p0, int p1, bool p2, bool p3) | db | title+0x4a92e20 |
| E02F15F695C3DB46 | SET_VEHICLE_DOOR_SHUT | void SET_VEHICLE_DOOR_SHUT(Vehicle p0, int p1, bool p2) | db | title+0x4a92e90 |
| 56B70723DC7E6882 | SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS | void SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS(Any p0, Any p1, Any p2) | stub | title+0x4a92ef0 |
| 88EA2F09E464074E |  | slots `v v i` -> `-` |  | title+0x4a92f30 |
| 047290F0CA65715E | SET_VEHICLE_DOORS_LOCKED_FOR_PLAYER | void SET_VEHICLE_DOORS_LOCKED_FOR_PLAYER(Any p0, Any p1, Any p2, Any p3) | stub | title+0x4a92fa0 |
| F8A2AA2669087595 | SET_VEHICLE_DOORS_LOCKED | void SET_VEHICLE_DOORS_LOCKED(Vehicle p0, int p1) | db | title+0x4a92fe0 |
| A4EE0DA55B00329B | SET_VEHICLE_DOORS_SHUT | void SET_VEHICLE_DOORS_SHUT(Vehicle p0, bool p1) | db | title+0x4a93040 |
| 58E3D977B71B3EC8 | SET_VEHICLE_ENGINE_CAN_DEGRADE | void SET_VEHICLE_ENGINE_CAN_DEGRADE(Vehicle p0, bool p1) | db | title+0x4a930a0 |
| 74B9AB107423A466 | SET_VEHICLE_ENGINE_HEALTH | void SET_VEHICLE_ENGINE_HEALTH(Vehicle p0, float p1) | db | title+0x4a93100 |
| 3465D18749B305EB | SET_VEHICLE_ENGINE_ON | void SET_VEHICLE_ENGINE_ON(Vehicle p0, bool p1, bool p2, bool p3) | ours | (vehicle, on, instantly, disableAutoStart). Live 2026-12-08: turning off needs disableAutoStart true, or a seated driver starts it again. |
| C46B9C49394640ED | SET_VEHICLE_EXCLUSIVE_DRIVER | void SET_VEHICLE_EXCLUSIVE_DRIVER(Vehicle p0, Entity p1, int p2) | db | title+0x4a931d0 |
| 989E1E5C5BFD6C63 | SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE | void SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE(Vehicle p0, bool p1) | db | title+0x4a93240 |
| DC8C912209CD9763 |  | slots `v i` -> `-` |  | title+0x4a932a0 |
| 562E51A9867EED7D | SET_VEHICLE_FIXED | void SET_VEHICLE_FIXED(Vehicle p0) | db | title+0x4a93300 |
| E58DF7C6A242574A |  | slots `v i` -> `-` |  | title+0x4a93360 |
| 60ED09180606D50B | SET_VEHICLE_FORWARD_SPEED | void SET_VEHICLE_FORWARD_SPEED(Vehicle p0, float p1, bool p2) | db | title+0x4a933c0 |
| 080B82B65DBB2DCF |  | slots `v f` -> `-` |  | title+0x4a93420 |
| 9408EC238C9C66B2 |  | slots `v i` -> `-` |  | title+0x4a93480 |
| 588ADBCC60B33179 |  | slots `v i` -> `-` |  | title+0x4a934e0 |
| 3B1668EF6E41AE51 | SET_VEHICLE_HANDBRAKE | void SET_VEHICLE_HANDBRAKE(Vehicle p0, bool p1) | db | title+0x4a93540 |
| 12C6863A44A5C057 | SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER | void SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER(Vehicle p0, bool p1) | db | title+0x4a935a0 |
| A8F21F3C1960BF50 | SET_VEHICLE_HAS_MUTED_SIRENS | void SET_VEHICLE_HAS_MUTED_SIRENS(Vehicle vehicle, bool muted) | untested | Inferred by the Kerosene team (https://kerosene.gg/research/vehicles/sirens/). The VEHICLE catalog matches the slots. The effect of unmuting a vehicle with its lights on needs an in-game check. |
| F407B85AD006F6F0 |  | slots `v` -> `-` |  | title+0x4a93660 |
| 5BA55E03DADDAC37 | SET_VEHICLE_HAS_STRONG_AXLES | void SET_VEHICLE_HAS_STRONG_AXLES(Vehicle p0, bool p1) | db | title+0x4a936c0 |
| FD75FA0D36FC7AA1 | SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS | void SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS(Vehicle p0, bool p1) | db | title+0x4a93720 |
| 88638E3B8C6873BA |  | slots `v i` -> `-` |  | title+0x4a93780 |
| 815106AA134B48C1 |  | slots `v i` -> `-` |  | title+0x4a937e0 |
| 251E01C350C5B397 |  | slots `v i` -> `-` |  | title+0x4a93840 |
| 1561A233A564614A |  | slots `v i i` -> `-` |  | title+0x4a938a0 |
| 6A33BF09560E28AE | SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED | void SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED(Vehicle p0, int p1, int p2) | db | title+0x4a93910 |
| 02AFE25D3E7BD0BF | SET_VEHICLE_INFLUENCES_WANTED_LEVEL | void SET_VEHICLE_INFLUENCES_WANTED_LEVEL(Vehicle p0, bool p1) | db | title+0x4a93970 |
| 0A0EB658A09199B2 |  | slots `v i` -> `-` |  | title+0x4a939d0 |
| 93A7DA1AAB7FF2C7 | SET_VEHICLE_IS_CONSIDERED_BY_PLAYER | void SET_VEHICLE_IS_CONSIDERED_BY_PLAYER(Vehicle p0, bool p1) | db | title+0x4a93a30 |
| 8B9E8081D61EC556 |  | slots `v i` -> `-` |  | title+0x4a93a90 |
| 200DA36593CD037E | SET_VEHICLE_IS_STOLEN | void SET_VEHICLE_IS_STOLEN(Vehicle p0, bool p1) | db | title+0x4a93af0 |
| 17C5DC7CEAB64580 | SET_VEHICLE_KEEP_ENGINE_ON_WHEN_ABANDONED | void SET_VEHICLE_KEEP_ENGINE_ON_WHEN_ABANDONED(Vehicle p0, bool p1) | db | title+0x4a93b50 |
| D5CB7CBD91099B78 |  | slots `v i` -> `-` |  | title+0x4a93bb0 |
| 6AD351829D60F5F1 | SET_VEHICLE_LIGHTS | void SET_VEHICLE_LIGHTS(Vehicle p0, int p1) | db | title+0x4a93c10 |
| 79114035708A6BE3 | SET_VEHICLE_LIMIT_SPEED_WHEN_PLAYER_INACTIVE | void SET_VEHICLE_LIMIT_SPEED_WHEN_PLAYER_INACTIVE(Vehicle p0, bool p1) | db | title+0x4a93c70 |
| 615133F0A0A1D4E4 | SET_VEHICLE_LOD_MULTIPLIER | void SET_VEHICLE_LOD_MULTIPLIER(Vehicle p0, float p1) | db | title+0x4a93cd0 |
| D264EE6C33562751 |  | slots `v f` -> `-` |  | title+0x4a93d30 |
| AD1695F626AD9EE8 |  | slots `v i i` -> `-` |  | title+0x4a93d90 |
| 3A33F4F946FA55EE |  | slots `v i` -> `-` |  | title+0x4a93df0 |
| 7991D342A806DA20 |  | slots `q i` -> `-` |  | title+0x4a93e50 |
| E0EF4FFB6A7C23C7 | _SET_VEHICLE_NEEDS_KEYS | void _SET_VEHICLE_NEEDS_KEYS(Vehicle vehicle, bool toggle) | untested | title+0x4a93ea0. Sets bit 13 of the car's key lock flag word. A modern car with it set shows the game's key offer and will not start; the game clears it on a car that has run. The name is a community guess for this hash. Not yet called through FasterMP's car.unlock_keys and car.lock_keys in the game. |
| EF7185CF3B34C7C6 | _SET_VEHICLE_NEVER_UNLOCKS | void _SET_VEHICLE_NEVER_UNLOCKS(Vehicle vehicle, bool toggle) | untested | title+0x4a93f00. Sets bit 12 of the car's key lock flag word. With it set the lock holds on a car that has run. The name is a community guess for this hash. Not yet called through FasterMP's car.unlock_keys and car.lock_keys in the game. |
| B7820AED37E20D40 |  | slots `v i` -> `-` |  | title+0x4a93f60 |
| A654094DF6368F51 | SET_VEHICLE_NOT_STEALABLE_AMBIENTLY | void SET_VEHICLE_NOT_STEALABLE_AMBIENTLY(Vehicle p0, bool p1) | db | title+0x4a93fc0 |
| FE1F80AD8D9CCCDA | SET_VEHICLE_ON_GROUND_PROPERLY | bool SET_VEHICLE_ON_GROUND_PROPERLY(Vehicle p0, bool p1, int p2, bool p3) | db | title+0x4a94020 |
| 6F3C6EA75E7D4D13 |  | slots `v i i v` -> `-` |  | title+0x4a94090 |
| 25E1A7CCE49C0CF5 |  | slots `v i` -> `-` |  | title+0x4a94110 |
| 1C4136B3954D6E71 | SET_VEHICLE_PETROL_TANK_HEALTH | void SET_VEHICLE_PETROL_TANK_HEALTH(Vehicle p0, float p1) | db | title+0x4a94170 |
| 5B8FBCE89C08F648 |  | slots `v i` -> `-` |  | title+0x4a941d0 |
| 112FE25D2FF11EC7 |  | slots `v f` -> `-` |  | title+0x4a94230 |
| 70E8DE0B9AD8EDB8 | SET_VEHICLE_PROVIDES_COVER | void SET_VEHICLE_PROVIDES_COVER(Vehicle p0, bool p1, bool p2) | db | title+0x4a94290 |
| D377B03B40FA2AC5 |  | slots `i` -> `-` |  | title+0x4a94300 |
| 119635536CC86D8E |  | slots `v i` -> `-` |  | title+0x4a94350 |
| 045FA25F3C663376 |  | slots `v i` -> `-` |  | title+0x4a943b0 |
| 29FD7AC33D19D987 | _SET_VEHICLE_ROAD_LINK_FORCED | void _SET_VEHICLE_ROAD_LINK_FORCED(Vehicle p0, Vector3 p1, Vector3 p2) | db | title+0x4a94410 |
| 67096786675FFCB9 |  | slots `v f` -> `-` |  | title+0x4a94480 |
| 656F4E4D7BF52DB0 |  | slots `v i i i` -> `-` |  | title+0x4a944e0 |
| FA91C563F03ADBB8 |  | slots `v i` -> `-` |  | title+0x4a94550 |
| 99A4C19248641873 | SET_VEHICLE_SHOOT_AT_TARGET | void SET_VEHICLE_SHOOT_AT_TARGET(Vehicle p0, Entity p1, Entity p2, int p3, int p4) | db | title+0x4a945b0 |
| BF8DB1700AE93DC1 | SET_VEHICLE_SIREN | void SET_VEHICLE_SIREN(Vehicle vehicle, bool toggle) | ours | title+0x4A94660 -> worker +0x4A9C510 (IDA on 1.0.2.1). Turns the vehicle's siren on or off. Tested in the game on the driver's own car: with true and no siren state set it changed nothing seen or heard, and with a state set it added nothing to it. |
| 93B1AD06A957D264 |  | slots `v i` -> `-` |  | title+0x4a946c0 |
| 8604DA1A956F997C |  | slots `v i` -> `-` |  | title+0x4a94720 |
| 1B9107B9A2DDFF65 |  | slots `v i` -> `-` |  | title+0x4a94780 |
| 3DF58423E9949391 |  | slots `v i` -> `-` |  | title+0x4a947e0 |
| 422CD0CBFB0FA862 |  | slots `v` -> `-` |  | title+0x4a94840 |
| 1F7F88DEDC5C5479 | SET_VEHICLE_STAYS_FROZEN_WHEN_CLEANED_UP | void SET_VEHICLE_STAYS_FROZEN_WHEN_CLEANED_UP(Vehicle p0, bool p1) | db | title+0x4a948a0 |
| 1611B03C7B2551EE | SET_VEHICLE_STEER_BIAS | void SET_VEHICLE_STEER_BIAS(Vehicle p0, float p1) | db | title+0x4a94900 |
| B7AF8A9837B1EC7B | SET_VEHICLE_STOP_INSTANTLY_WHEN_PLAYER_INACTIVE | void SET_VEHICLE_STOP_INSTANTLY_WHEN_PLAYER_INACTIVE(Vehicle p0, bool p1) | db | title+0x4a94960 |
| 36077FC254CEAAEA | SET_VEHICLE_STRONG | void SET_VEHICLE_STRONG(Vehicle p0, bool p1) | db | title+0x4a949c0 |
| BF127666B81CD656 |  | slots `v i i i i` -> `-` |  | title+0x4a94a20 |
| 175210AED6D16017 |  | slots `v f` -> `-` |  | title+0x4a94a90 |
| 965BAB901B3D392E |  | slots `v i` -> `-` |  | title+0x4a94af0 |
| B355AA74DF65D1B5 |  | slots `v` -> `-` |  | title+0x4a94b50 |
| 9D56A17DE82BD0C7 |  | slots `v f` -> `-` |  | title+0x4a94bb0 |
| 066BB7701A1F08A3 |  | slots `v i i` -> `-` |  | title+0x4a94c10 |
| 7EBEF0D1E7E88C8D |  | slots `v i i f` -> `-` |  | title+0x4a94c70 |
| E96DF8FD94B93678 |  | slots `v i` -> `-` |  | title+0x4a94ce0 |
| CAEF901A142F5B16 | SET_VEHICLE_TYRES_CAN_BURST | void SET_VEHICLE_TYRES_CAN_BURST(Vehicle p0, bool p1) | db | title+0x4a94d40 |
| 8EC5D56B9177B454 | SET_VEHICLE_UNDRIVEABLE | void SET_VEHICLE_UNDRIVEABLE(Vehicle p0, bool p1) | db | title+0x4a94da0 |
| A7EA74E43F9AD851 |  | slots `v i i v i i i` -> `-` |  | title+0x4a94e00 |
| 9042E078A5544F60 | _SET_VEHICLE_WET_LEVEL | void _SET_VEHICLE_WET_LEVEL(Vehicle p0, float p1) | db | title+0x4a94e90 |
| 8654434E3B9D386C | SET_VEHICLE_WHEELS_CAN_BREAK_OFF_WHEN_BLOW_UP | void SET_VEHICLE_WHEELS_CAN_BREAK_OFF_WHEN_BLOW_UP(Vehicle p0, bool p1) | db | title+0x4a94ef0 |
| FD8A04887C6EC83B | SET_VEHICLE_WHEELS_CAN_BREAK | void SET_VEHICLE_WHEELS_CAN_BREAK(Vehicle p0, bool p1) | db | title+0x4a94f50 |
| 45EDAF98C943DDED |  | slots `v i` -> `-` |  | title+0x4a94fb0 |
| F912E34CC5C474BD |  | slots `v i` -> `-` |  | title+0x4a95010 |
| 653CCE72EB25BF95 |  | slots `v i` -> `-` |  | title+0x4a95070 |
| 0225E7D183F9CCF4 | STOP_BRINGING_VEHICLE_TO_HALT | void STOP_BRINGING_VEHICLE_TO_HALT(Vehicle p0) | db | title+0x4a958c0 |
| 528B413D75A2E3E8 |  | slots `v` -> `-` |  | title+0x4a95920 |
| 16CFD25ABCDDB94E |  | slots `v` -> `-` |  | title+0x4a95980 |
| 2D3301DFFC5A2B99 |  | slots `v i` -> `-` |  | title+0x4a959e0 |
| F11E7CCD193A47CC |  | slots `v` -> `-` |  | title+0x4a95a40 |
| 22F74E670A7452D6 |  | slots `v` -> `q` |  | title+0x4a95aa0 |
| D7975CEE62DF45D9 |  | slots `v` -> `q` |  | title+0x4a95b00 |
| 88B978908781BCB8 | _SET_TRAIN_LEAVE_STATION | void _SET_TRAIN_LEAVE_STATION(Vehicle p0) | db | title+0x4a962d0 |
| 868063AAEC38E430 |  | slots `v` -> `-` |  | title+0x4a96330 |
| B9B374CC2F030170 |  | slots `v v f i` -> `-` |  | title+0x4a96390 |
| 45CA593B91381B6F |  | slots `v v i` -> `-` |  | title+0x4a96400 |
| DC8C88C37BC1E494 |  | slots `v i` -> `-` |  | title+0x4a96470 |
| 9CA33D4D301EDD13 | _TRIGGER_TRAIN_WHISTLE | void _TRIGGER_TRAIN_WHISTLE(Vehicle p0, int p1, bool p2, bool p3) | db | title+0x4a964d0 |
| CC7409CF0061A380 |  | slots `q` -> `q` |  | title+0x4a96540 |
| 03029916C19AE4B1 |  | slots `v q q i i` -> `q` |  | title+0x4a965a0 |
| 14DE7FE35905C6C5 |  | slots `v i` -> `q` |  | title+0x4a96690 |
| 264BF4E193553E32 |  | slots `v x2 i q` -> `q` |  | title+0x4a96700 |
| F26BBB12D65832CF |  | slots `i q` -> `q` |  | title+0x4a96770 |
| 2F6D5909FD4B7B21 |  | slots `v q` -> `q` |  | title+0x4a967d0 |
| 21B255C247FD2A6A |  | slots `v q` -> `q` |  | title+0x4a96840 |
| EAD93914F4F2AE6F |  | slots `v q` -> `q` |  | title+0x4a96890 |
| 50C39669FE3B360B |  | slots `i b q` -> `q` |  | title+0x4a96900 |
| BDC5878F83A3A124 |  | slots `v i q q q` -> `q` |  | title+0x4a96960 |
| 0D46664DF32F38CB |  | slots `v q q q` -> `q` |  | title+0x4a969c0 |
| F99B968CFED35C94 |  | slots `i i` -> `q` |  | title+0x4a96a20 |
| 658EC017F69F28BD |  | slots `v` -> `-` |  | title+0x4a96a80 |
| 3662484A019EC053 |  | slots `v i` -> `-` |  | title+0x4a96ae0 |
| D24BF2C8F2E87588 |  | slots `v f` -> `-` |  | title+0x4a96b40 |
| 13271B19192BEE83 |  | slots `v f` -> `-` |  | title+0x4a96ba0 |
| 2D38D84FA78DE555 |  | slots `v i i` -> `q` |  | title+0x4a96c00 |
| 2018D503E01EC7B9 |  | slots `v v` -> `-` |  | title+0x4a96c70 |
| 4ED3FB8C7EAA94AF | _VEHICLE_IS_KEY_LOCKED | bool _VEHICLE_IS_KEY_LOCKED(Vehicle vehicle) | untested | title+0x4a96d60. Whether the car's key lock is on: bit 12 or bit 13 of one flag word (see _SET_VEHICLE_NEEDS_KEYS and _SET_VEHICLE_NEVER_UNLOCKS). The name is a community guess for this hash. Not yet called through FasterMP's car.key_locked in the game. |
