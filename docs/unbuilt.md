# The map of the unbuilt

Written by `tests/step_conformance.rs` over every capture on disk: for each pair of
consecutive dumps, the inexact reasons (the unbuilt subsystem a hook reported) and the
classes that differ, by frequency, each with one example pair. Regenerate with
`BROODLING_STEP_REPORT=docs/unbuilt.md cargo test --release -p broodling-oracle
--test step_conformance`.

```text
5247 pairs: 5131 equal, 105 inexact, 11 differing while exact
first inexact reason of each pair:
     49  order 0x3f (secondary)  [mix-f9495 f9495->f9496 Frame { triggers: true }] 
     40  order 0x41 (every frame)  [mix-f9495 f9512->f9513 Frame { triggers: true }] 
     10  order 0x3d (gated)  [mix-f9495 f9500->f9501 Frame { triggers: true }] 
      2  command 0x27  [mix-f9495 f9554->f9555 Frame { triggers: true }] 
      2  hangar, nuke and nydus links at death  [mix-f9495 f9534->f9535 Frame { triggers: true }] 
      2  order 0x3b (gated)  [mix-f9495 f9499->f9500 Frame { triggers: true }] 
inexact reasons, every one per pair:
    105  order 0x3f (secondary)  [mix-f9495 f9495->f9496 Frame { triggers: true }] 
     40  order 0x41 (every frame)  [mix-f9495 f9512->f9513 Frame { triggers: true }] 
     15  order 0x3d (gated)  [mix-f9495 f9500->f9501 Frame { triggers: true }] 
      2  command 0x27  [mix-f9495 f9554->f9555 Frame { triggers: true }] 
      2  hangar, nuke and nydus links at death  [mix-f9495 f9534->f9535 Frame { triggers: true }] 
      2  order 0x3b (gated)  [mix-f9495 f9499->f9500 Frame { triggers: true }] 
classes differing in exact pairs:
      7  held.trigger state  [anthem-f14195 f14231->f14232 Frame { triggers: true }] 1 of 1; game: game (8, 45, [3, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0]), engine (8, 0, [0, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0])
      4  held.trigger lists  [anthem-f14195 f14226->f14227 Frame { triggers: true }] 1 of 1; game: game [2, 0, 0, 0, 0, 0, 0, 0], engine [2, 2, 0, 0, 0, 0, 0, 0]
      3  held.trigger  [anthem-f14195 f14231->f14232 Frame { triggers: true }] 1 of 2; player 0 trigger 0: game (9, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0], 64, 64), engine (0, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, 64)
classes differing in inexact pairs:
    104  unit.build time  [mix-f9495 f9495->f9496 Frame { triggers: true }] 1 of 246; unit 3155 (type 0x55): game 71, engine 72
    104  unit.hp  [mix-f9495 f9495->f9496 Frame { triggers: true }] 1 of 246; unit 3155 (type 0x55): game 2008, engine 1964
     20  flingy.move target  [mix-f9495 f9500->f9501 Frame { triggers: true }] 1 of 266; unit 3181 (type 0x53): game Target { pos: Point { x: 272, y: 604 }, unit: None }, engine Target { pos: Point { x: 221, y: 360 }, unit: None }
     20  flingy.next waypoint  [mix-f9495 f9500->f9501 Frame { triggers: true }] 1 of 266; unit 3181 (type 0x53): game Point { x: 272, y: 604 }, engine Point { x: 272, y: 555 }
     18  flingy.facing target  [mix-f9495 f9509->f9510 Frame { triggers: true }] 1 of 266; unit 3181 (type 0x53): game Point { x: 139, y: 389 }, engine Point { x: 272, y: 604 }
     16  unit.move target timer  [mix-f9495 f9500->f9501 Frame { triggers: true }] 1 of 246; unit 3181 (type 0x53): game 15, engine 0
     13  flingy.flags  [mix-f9495 f9500->f9501 Frame { triggers: true }] 1 of 266; unit 3181 (type 0x53): game 2, engine 18
     10  unit.flags  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game "0x04170001", engine "0x04130001"
     10  unit.order target  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game Target { pos: Point { x: 139, y: 389 }, unit: Some(3236) }, engine Target { pos: Point { x: 0, y: 0 }, unit: None }
      9  unit.order state  [mix-f9495 f9512->f9513 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game 2, engine 0
      7  unit.order wait  [mix-f9495 f9499->f9500 Frame { triggers: true }] 1 of 246; unit 3181 (type 0x53): game 0, engine 8
      6  flingy.facing  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game 233, engine 8
      6  flingy.movement direction  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game 233, engine 8
      6  image.iscript wait  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 831; unit 3169 (type 0x55) sprite image 0 (id 147): game 91, engine 90
      6  unit.order  [mix-f9495 f9499->f9500 Frame { triggers: true }] 1 of 246; unit 3181 (type 0x53): game 61, engine 59
      5  flingy.exact position  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game (66048, 148992), engine (69632, 162816)
      5  flingy.new direction  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game 233, engine 8
      5  flingy.position  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game Point { x: 258, y: 582 }, engine Point { x: 272, y: 636 }
      5  held.unit hangar  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3181 (type 0x53): game Some((Some(3160), Some(3169), 1, 1)), engine Some((Some(3169), None, 2, 0))
      5  image.frame  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 831; unit 3169 (type 0x55) sprite image 0 (id 147): game 3, engine 1
      4  held.unit hangar child  [mix-f9495 f9511->f9512 Frame { triggers: true }] 2 of 246; unit 3160 (type 0x55): game Some((Some(3181), None, None, 0)), engine Some((Some(3181), None, Some(3169), 0))
      4  sprite.flags  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 446; unit 3169 (type 0x55) sprite: game 0, engine 32
      4  sprite.position  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 446; unit 3169 (type 0x55) sprite: game Point { x: 258, y: 582 }, engine Point { x: 272, y: 636 }
      4  sprite.visibility  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 446; unit 3169 (type 0x55) sprite: game 9, engine 0
      4  unit.order timer  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3181 (type 0x53): game 60, engine 0
      4  unit.status cycle  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game 3, engine 4
      3  flingy.velocity  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 269; unit 3169 (type 0x55): game (-685, -1080), engine (250, -1255)
      3  image.direction  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 831; unit 3169 (type 0x55) sprite image 0 (id 147): game 3, engine 1
      3  list.hidden  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 1; hidden: game [3154, 3242, 3290, 3227, 3153, 3155, 3159, 3160, 3219, 3206, 3224, 3214], engine [3154, 3242, 3290, 3227, 3153, 3155, 3169, 3159, 3160, 3219, 3206, 3224, 3214]
      3  pool.free  [mix-f9495 f9532->f9533 Frame { triggers: true }] 2 of 5; lone sprites: game 824, engine 823
      3  unit.death timer  [mix-f9495 f9512->f9513 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game 90, engine 0
      3  unit.movement state  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game 0, engine 6
      3  unit.order signal  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 246; unit 3169 (type 0x55): game 1, engine 0
      2  bullet.count  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 1; bullets: game 18, engine 17
      2  bullet.free list  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 1; bullets: game [386, 392, 375, 369, 382, 391, 373, 388, 379, 393, 377, 0, 372, 396, 368, 367, 366, 365, 364, 363, 362, 361, 360, 359, 358, 357, 356, 355, 354, 353, 352, 351, 3, engine [384, 392, 375, 386, 369, 382, 391, 373, 388, 379, 393, 377, 0, 372, 396, 368, 367, 366, 365, 364, 363, 362, 361, 360, 359, 358, 357, 356, 355, 354, 353, 352, 3
      2  bullet.parent  [mix-f9495 f9532->f9533 Frame { triggers: true }] 14 of 17; bullet 3 (weapon 82): game Some(3181), engine Some(3172)
      2  bullet.player  [mix-f9495 f9532->f9533 Frame { triggers: true }] 4 of 17; bullet 6 (weapon 63): game 0, engine 3
      2  bullet.slots  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 1; bullets: game [380, 384, 398, 371, 381, 374, 387, 390, 397, 376, 399, 394, 383, 378, 389, 370, 395, 385], engine [380, 398, 371, 381, 374, 387, 390, 397, 376, 399, 394, 383, 378, 389, 370, 395, 385]
      2  bullet.target  [mix-f9495 f9532->f9533 Frame { triggers: true }] 14 of 17; bullet 3 (weapon 82): game Target { pos: Point { x: 139, y: 389 }, unit: Some(3236) }, engine Target { pos: Point { x: 4032, y: 336 }, unit: Some(3267) }
      2  bullet.weapon  [mix-f9495 f9532->f9533 Frame { triggers: true }] 5 of 17; bullet 3 (weapon 82): game 82, engine 63
      2  finder.length  [mix-f9495 f9511->f9512 Frame { triggers: true }] 2 of 2; x: game 462, engine 460
      2  finder.x  [mix-f9495 f9511->f9512 Frame { triggers: true }] 357 of 460; x[103]: game (3169, 256), engine (3181, 256)
      2  finder.y  [mix-f9495 f9511->f9512 Frame { triggers: true }] 232 of 460; y[228]: game (3169, 580), engine (3178, 588)
      2  flingy.id  [mix-f9495 f9532->f9533 Frame { triggers: true }] 5 of 263; bullet 3 (weapon 82) flingy: game 172, engine 153
      2  flingy.speed  [mix-f9495 f9532->f9533 Frame { triggers: true }] 13 of 263; unit 3169 (type 0x55): game (0, 0), engine (4096, 4096)
      2  flingy.target direction  [mix-f9495 f9532->f9533 Frame { triggers: true }] 11 of 263; bullet 2 (weapon 63) flingy: game 76, engine 120
      2  flingy.top speed  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 264; unit 3158 (type 0x55): game 4096, engine 2048
      2  image.draw function  [mix-f9495 f9532->f9533 Frame { triggers: true }] 6 of 797; lone sprite 7 (id 273) image 0 (id 335): game 0, engine 9
      2  image.flags  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 831; unit 3169 (type 0x55) sprite image 0 (id 147): game 58, engine 56
      2  image.frameset  [mix-f9495 f9532->f9533 Frame { triggers: true }] 15 of 797; lone sprite 1 (id 373) image 0 (id 443): game 2, engine 1
      2  image.ids  [mix-f9495 f9532->f9533 Frame { triggers: true }] 163 of 446; lone sprite 7 (id 273): game [335], engine [443]
      2  image.iscript animation  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 797; unit 3169 (type 0x55) sprite image 0 (id 147): game 13, engine 11
      2  image.iscript header  [mix-f9495 f9532->f9533 Frame { triggers: true }] 78 of 797; lone sprite 7 (id 273) image 0 (id 335): game 6332, engine 5278
      2  image.iscript pos  [mix-f9495 f9532->f9533 Frame { triggers: true }] 20 of 797; unit 3169 (type 0x55) sprite image 0 (id 147): game 31164, engine 11709
      2  list.active  [mix-f9495 f9511->f9512 Frame { triggers: true }] 1 of 1; active: game [0, 3169, 3156, 3240, 3244, 3157, 3243, 3184, 3166, 3223, 3181, 3162, 3163, 3161, 3167, 3168, 3176, 3164, 3165, 3172, 3173, 3170, 3171, 3178, 3182, 3174, 3177, , engine [0, 3156, 3240, 3244, 3157, 3243, 3184, 3166, 3223, 3181, 3162, 3163, 3161, 3167, 3168, 3176, 3164, 3165, 3172, 3173, 3170, 3171, 3178, 3182, 3174, 3177, 3179, 
      2  lone.count  [mix-f9495 f9532->f9533 Frame { triggers: true }] 1 of 1; lone sprites: game 176, engine 177
      2  rng seed  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 1; game: game 170277693, engine 1319200204
      2  sprite.elevation  [mix-f9495 f9532->f9533 Frame { triggers: true }] 2 of 446; lone sprite 7 (id 273): game 1, engine 5
      2  sprite.id  [mix-f9495 f9532->f9533 Frame { triggers: true }] 163 of 446; lone sprite 7 (id 273): game 273, engine 373
      2  sprite.player  [mix-f9495 f9532->f9533 Frame { triggers: true }] 41 of 446; lone sprite 8 (id 36): game 11, engine 0
      2  unit.build queue  [mix-f9495 f9554->f9555 Frame { triggers: true }] 1 of 245; unit 3181 (type 0x53): game [85, 85, 85, 228, 85], engine [85, 85, 228, 228, 85]
      2  unit.buttons  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 244; unit 3155 (type 0x55): game 85, engine 231
      2  unit.finder indices  [mix-f9495 f9511->f9512 Frame { triggers: true }] 211 of 246; unit 0 (type 0xbc): game Some([254, 260, 416, 424]), engine Some([252, 258, 414, 422])
      2  unit.secondary order state  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 244; unit 3181 (type 0x53): game 0, engine 2
      2  unit.secondary order target  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 244; unit 3181 (type 0x53): game Target { pos: Point { x: 0, y: 0 }, unit: None }, engine Target { pos: Point { x: 0, y: 0 }, unit: Some(3155) }
      1  bullet.death timer  [mix-f9495 f9596->f9597 Frame { triggers: true }] 2 of 21; bullet 9 (weapon 14): game 255, engine 251
      1  bullet.state  [mix-f9495 f9596->f9597 Frame { triggers: true }] 2 of 21; bullet 9 (weapon 14): game 5, engine 2
      1  counter.all  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 228; type 0x55: game [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], engine [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
      1  counter.completed  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 228; type 0x55: game [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], engine [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
      1  flingy.acceleration  [mix-f9495 f9596->f9597 Frame { triggers: true }] 2 of 266; bullet 9 (weapon 14) flingy: game 0, engine 850
      1  flingy.movement type  [mix-f9495 f9596->f9597 Frame { triggers: true }] 2 of 266; bullet 9 (weapon 14) flingy: game 2, engine 1
      1  flingy.turn rate  [mix-f9495 f9596->f9597 Frame { triggers: true }] 2 of 266; bullet 9 (weapon 14) flingy: game 0, engine 131
      1  list.free  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 1; free: game [3236, 3169, 3183, 3152, 3151, 3150, 3149, 3148, 3147, 3146, 3145, 3144, 3143, 3142, 3141, 3140, 3139, 3138, 3137, 3136, 3135, 3134, 3133, 3132, 3131, 3130, 312, engine [3158, 3236, 3169, 3183, 3152, 3151, 3150, 3149, 3148, 3147, 3146, 3145, 3144, 3143, 3142, 3141, 3140, 3139, 3138, 3137, 3136, 3135, 3134, 3133, 3132, 3131, 313
      1  list.player  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 12; player 0: game [3158, 3155, 3154, 3156, 3159, 3160, 3162, 3164, 3166, 3168, 3171, 3172, 3174, 3177, 3181, 3182, 3185, 3188, 3189, 3190, 3191, 3194, 3195, 3197, 3198, 3288, 320, engine [3155, 3154, 3156, 3159, 3160, 3162, 3164, 3166, 3168, 3171, 3172, 3174, 3177, 3181, 3182, 3185, 3188, 3189, 3190, 3191, 3194, 3195, 3197, 3198, 3288, 3201, 320
      1  path.record  [mix-f9495 f9529->f9530 Frame { triggers: true }] 1 of 1024; path 12: game [2, 1, 70, 2, 162, 0, 157, 1, 153, 0, 147, 1, 42, 37, 0, 0, 42, 45, 0, 0, 0, 16, 0, 0, 1, 17, 0, 2, 2, 0, 4, 2, 2, 1, 6, 2, 194, 0, 198, 1, 162, 0, 157, 1, 153,, engine [2, 1, 70, 2, 162, 0, 157, 1, 153, 0, 147, 1, 42, 37, 0, 0, 42, 45, 0, 0, 0, 16, 0, 0, 0, 17, 0, 2, 2, 0, 4, 2, 2, 1, 6, 2, 194, 0, 198, 1, 162, 0, 157, 1, 153,
      1  player.minerals  [mix-f9495 f9554->f9555 Frame { triggers: true }] 1 of 12; player 0: game 312, engine 327
      1  unit count  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 1; game: game 245, engine 244
      1  unit.build slot  [mix-f9495 f9567->f9568 Frame { triggers: true }] 1 of 244; unit 3181 (type 0x53): game 0, engine 4
      1  unit.clearance  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 245; unit 3158 (type 0x55): game [0, 0, 0, 0], engine [136, 484, 392, 740]
      1  unit.has sprite  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 245; unit 3158 (type 0x55): game true, engine false
      1  unit.secondary order wait  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 245; unit 3158 (type 0x55): game 0, engine 1
      1  unit.use counter  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 245; unit 3158 (type 0x55): game 2, engine 1
      1  unit.wireframe seed  [mix-f9495 f9568->f9569 Frame { triggers: true }] 1 of 245; unit 3158 (type 0x55): game 248, engine 203
```
