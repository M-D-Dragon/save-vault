# Inventaire complet des jeux et décodeurs dans SaveVault

Ce document est généré **directement depuis le code source actuel de SaveVault** (`src-tauri/`) et le dépôt de référence `use-ref`.

## Résumé chiffré (mesuré dans le code)

- **Détection automatique PC (`src-tauri/known_games.json`)** : **49 640 jeux** connus (chemins Windows/Documents/AppData/SavedGames, plus détection heuristique illimitée et dossiers personnalisés).
- **Couches de déchiffrement, décompression et conteneurs (`src-tauri/src/decoders/mod.rs`)** : **173 variantes `GameLayer`** (couvrant AES-128/192/256 ECB/CBC/CTR/CFB/GCM, Blowfish-LE, Camellia, 3DES, RC4, XOR, rolling-XOR, ROT/décalage, zlib/gzip/deflate/LZ4/zstd/LZMA/XZ/BZip2/LZO1X/LZF/Snappy/Oodle, conteneurs Unreal/Unity/Source/Larian/Paradox/FromSoftware/CDPR/Koei/Capcom/Square/Atlus/SEGA/Sony/Nintendo/Sega).
- **Correctifs de sommes de contrôle binaires (`src-tauri/src/decoders/companions.rs`)** : **32 signatures** post-édition (`fix_binary_checksums`) + détecteur générique `sumfind` (15 algorithmes) + mise à jour des fichiers compagnons (Persona 4 Golden, Neptunia, LEGO Star Wars, Mechanicus, No Man's Sky, Stardew Valley).
- **Base console Apollo (`src-tauri/src/apollo/patches.xz`)** : **2 400 fichiers `.savepatch`** répartis sur 7 plateformes :
  - **DC** : 1 patchs (1 titres distincts nommés dans les en-têtes)
  - **PS1** : 80 patchs (80 titres distincts nommés dans les en-têtes)
  - **PS2** : 67 patchs (67 titres distincts nommés dans les en-têtes)
  - **PS3** : 1801 patchs (1801 titres distincts nommés dans les en-têtes)
  - **PS4** : 255 patchs (255 titres distincts nommés dans les en-têtes)
  - **PSP** : 73 patchs (73 titres distincts nommés dans les en-têtes)
  - **PSV** : 123 patchs (123 titres distincts nommés dans les en-têtes)
- **Analyseurs natifs dédiés dans SaveVault (`src-tauri/src/*.rs`)** : JSON, INI, XML, `.reg` (Windows Registry / Unity PlayerPrefs UTF-16LE), GVAS (Unreal UE4/UE5 + Palworld Oodle/zlib), NRBF (.NET BinaryFormatter / Unity multi-blobs), SOL (Flash AMF0), Ren'Py (Pickle PVM + ZIP + re-signature ECDSA P-256), RE Engine (`DSSS` Blowfish-LE + arbre typé `ree` pour 17+ titres), BND4 (*Elden Ring*, *Sekiro*, *Dark Souls*), Bethesda (`ESS`/`FOS`/`SAVE.DAT`), Insomniac `DAT1`/`1TAD`, CD Projekt REDengine (`Witcher 3` / `Cyberpunk 2077`), Remedy Northlight (`.chunk`), GTA San Andreas Definitive Edition, NBT (*Minecraft*), MessagePack, WGS (Xbox Game Pass PC), SQLite (ex. *Hogwarts Legacy*), LevelDB (*Minecraft Bedrock* `.mcworld`), et Scanner binaire + Inspecteur Hexadécimal.
- **Moteur & Catalogue `Lucasifium/universal-save-editor` (`src-tauri/use_engine/`)** : **679 jeux** catalogués dans `games.rs` (détection des emplacements + motifs de fichiers), **444+ parseurs `fmt/`**, **117 définitions TOML (`data/games/`)** et **toutes les fiches curatées `simple::Spec`** (champs nommés, objets par nom, tableaux et synchronisation des miroirs).

## 1. Décodeurs, déchiffreurs et conteneurs intégrés (`decoders/`)

### A. Moteurs et éditeurs majeurs
- **Capcom RE Engine (`decoders/re_engine/`)** : Blowfish-LE, ECDH/ECC, AES et re-signature MurmurHash3 (`DSSS`) :
  - *Autostrong* (5) : Resident Evil 2, Resident Evil 3, Resident Evil 7, Resident Evil Village, Devil May Cry 5
  - *Mandarin* (10) : Dead Rising Deluxe Remaster, Dragon's Dogma 2, Kunitsu-Gami: Path of the Goddess, Mega Man Star Force Legacy Collection, Monster Hunter Stories 3: Twisted Reflection, Monster Hunter Wilds, Onimusha: Way of the Sword, Pragmata, Resident Evil Requiem, Resident Evil Requiem Demo
  - *Lime* : Resident Evil 4 Remake (Steam)
  - *Citrus* : Monster Hunter Wilds / Pragmata / Resident Evil Requiem (ECDH)
- **Square Enix / Bandai Namco / SEGA / Atlus / Falcom (`decoders/square_sega_atlus.rs`)** :
  - Final Fantasy VII PC (`save*.ff7`), Final Fantasy VIII PC (`*.ff8`), Final Fantasy IX, Final Fantasy X/X-2 HD, Final Fantasy XIII (`ff13ed`), Final Fantasy XV, Final Fantasy XVI (PNG `svDt`), Final Fantasy Pixel Remaster (1 à VI), Final Fantasy VII Rebirth / VII Remake (`SVHD`), Forspoken
  - Kingdom Hearts HD (`PNG`), Kingdom Hearts III (`AES-256-ECB` lié au SteamID/Epic)
  - Dragon Quest XI / XI S, Dragon Quest Builders 2, FANTASIAN Neo Dimension
  - Persona 3 Reload (PC/Game Pass), Persona 4 Golden (`.binslot`), Persona 5 Royal, Metaphor / P5S
  - Trails from Zero / Trails to Azure (`zstd` + CLE AES), Trails through Daybreak / Kai, Trails of Cold Steel IV, Trails in the Sky 1st Chapter (`.dat` Zstd+CRC32)
  - Sword Art Online: Fatal Bullet, Ryu Ga Gotoku / Like a Dragon / Yakuza (0, Kiwami 1/2, 3-6, 7, Infinite Wealth, Ishin, Gaiden, Pirate Yakuza)
- **Koei Tecmo (`decoders/koei_tecmo.rs`)** :
  - *Katana Engine* (Nioh 1/2/3, Wo Long, Rise of the Ronin, Stranger of Paradise, Wild Hearts, Fate/Samurai Remnant, Atelier Yumia, Dynasty Warriors: Origins, Ninja Gaiden 2 Black...)
  - *Koei* (One Piece: Pirate Warriors 3 & 4, Dynasty Warriors 8 XL, Persona 5 Strikers), Attack on Titan 1 & 2, Attack on Titan 3 / Final Battle, Warriors Orochi 4, Warriors All-Stars, Samurai Warriors 4-II, Samurai Warriors 5 (`AES-128-CBC` Steam), Dynasty Warriors 7 XL
- **Jeux liés au compte Steam / Epic (`decoders/steam_keyed.rs`)** :
  - Borderlands 4 (`AES-256-ECB` + zlib + Adler32), DOOM Eternal (`AES-128-GCM`), Middle-earth: Shadow of War (`SOM3` `AES-256-CBC`), Samurai Warriors 5 (`AES-128-CBC`), Kingdom Hearts III
- **Conteneurs AAA & RPG (`decoders/containers.rs`, `containers_extra.rs`, `extra_ciphers.rs`)** :
  - **FromSoftware** : `BND4` (*Dark Souls Remastered*, *Dark Souls II / SotFS*, *Dark Souls III*, *Elden Ring*, *Elden Ring Nightreign*, *Sekiro*, *Armored Core VI*, *Dark Souls PTDE*)
  - **CD Projekt RED** : *The Witcher 2* (`DZIP`/LZF), *The Witcher 3* (`SNFHFZLC`/`NXZS` + LZ4), *Cyberpunk 2077* (`CSAV`/`CZLF` + LZ4)
  - **Larian Studios** : *Divinity: Original Sin 1 & 2*, *Baldur's Gate 3* (`LSPK` + `.lsf` + `.lsmf`)
  - **Paradox Interactive** : archives `.sav` (`SAV0`/`SAV1` ZIP) + synchronisation `meta` (*Crusader Kings III*, *Europa Universalis IV/V*, *Hearts of Iron IV*, *Stellaris*, *Victoria 3*)
  - **Rockstar / Capcom / WB / BioWare / Arkane / Bethesda** : Red Dead Redemption 1 & 2, Black Myth: Wukong, Borderlands 2 / Pre-Sequel / 3 / Tiny Tina's Wonderlands, Death Stranding 1 & 2, Phantom Blade Zero, Oblivion Remastered, Dishonored (UE3), Dishonored 2 (`ARKS6` + arithmétique), Deathloop, Atomic Heart, Hogwarts Legacy (SQLite), Batman: Arkham City (`.sgd` LZO1X), XCOM: Enemy Unknown / XCOM 2, Mass Effect 1/2/3 & LE & Andromeda, Deus Ex: Mankind Divided (`SGD6`), Sleeping Dogs (`TC01`), Dragon Age: The Veilguard (`<!--DAS`), Fable: The Lost Chapters (`FableSave!`), S.T.A.L.K.E.R. SoC/CS/CoP (LZO1X), Frontier Cobra (Jurassic World Evolution 1/2/3, Planet Zoo, Planet Coaster)
  - **Stratégie & Simulation** : Civilization V & VII, Kingdom Come: Deliverance (`.whs`), Anno / Underrail / RollerCoaster Tycoon 1 & 2 (`.sv4`/`.sv6`), OpenTTD, GreedFall, Legend of Grimrock, Astroneer, Satisfactory, Remnant 2, Ace Combat 8, Subnautica 2, Star Wars Jedi: Fallen Order / Survivor (géré nativement par `gvas.rs`), BioShock 1/2 Remastered (`RGMH`) & Infinite, Owlcat Pathfinder / Rogue Trader (`.zks`), Dragon's Dogma: Dark Arisen, Heroes of Might and Magic III (gzip laxiste)
- **Indés, chiffrement générique & texte (`decoders/crypto_games.rs`, `indie_action.rs`, `text_wrappers.rs`)** :
  - Unity Easy Save 3 (AES-128-CBC + PBKDF2, mots de passe Phasmophobia / Lethal Company / R.E.P.O. + trousseau), Godot Encrypted (`AES-256-CFB`), RPG Maker MV/MZ (`.rpgsave`/`.rmmzsave`/LZString), Ren'Py (`.save` + re-signature ECDSA P-256), Flash `.sol`
  - Terraria (AES-128-CBC + UTF-16LE), Hollow Knight & Silksong, Fallout Shelter, Axiom Verge, Megabonk, Eiyuden Chronicle: Hundred Heroes, Suikoden I & II HD, Dave the Diver, Slay the Spire, Bounty of One, Magicraft, Idle Slayer, CloverPit, Clicker Heroes, Last Epoch, Enter the Gungeon, The Messenger, Aliens: Fireteam Elite, Stoneshard, Dead Cells, No Man's Sky, Metro Exodus (`.player` / `DEZP`), Hades I & II (`luabins`), Wasteland 3 (`XLZF`), The Long Dark, Euro/American Truck Simulator (`SiiN`/AES-CBC), Metal Gear Solid V, Resident Evil 5, Minecraft Java (`.mca`/`.mcr`/`.mcc` NBT) & Bedrock (`.mcworld` LevelDB) & Dungeons, LEGO TT Games (RC4), Prey 2017 (`CRY3SDK`), EDF 5, Dragon Ball Xenoverse 2, Monster Hunter: World (Blowfish + SHA-1), Ys: Oath in Felghana / Ys VIII, Disgaea PC, Grim Dawn, Torchlight II & III, PAYDAY 2, Bloodstained, World War Z, Mad Max, CrossCode, Geometry Dash, Don't Starve, Hyper Light Drifter, Potion Craft, Bug Fables, Dead Island, Hotline Miami, Split Fiction, Chronicon, Assassin's Creed Anvil Engine, Wreckfest, Nine Sols, Inscryption (`LooseJson`), Antimatter Dimensions, Cookie Clicker, Haxe (`Dead Cells` / `Northgard` / etc.), TyranoScript, Cairn (`COPECK`).

### B. Correctifs automatiques de sommes de contrôle binaires (`fix_binary_checksums`)

- ASTLIBRA Revision
- Bayonetta
- Dead Space 2
- Dead Rising
- Dead Rising 2
- The Evil Within
- Trails of Cold Steel IV
- Final Fantasy VII
- Final Fantasy X
- Final Fantasy X-2
- Ghost of Tsushima
- GTA: San Andreas
- The Binding of Isaac
- Legend of Mana
- LEGO (HMGR)
- LEGO Star Wars
- Yu-Gi-Oh! Legacy of the Duelist
- Mafia III
- Mass Effect: Andromeda
- NieR Replicant
- Nioh 3
- Rune Factory 4 Special
- Sonic Adventure 2 (Chao)
- Saints Row: The Third
- Saints Row IV
- Samurai Warriors 2
- Warriors Orochi
- Valheim
- Trails in the Sky 1st Chapter
- Need for Speed: Most Wanted
- Mass Effect 2 / 3
- Ys VIII

### C. Support Consoles & Cartes mémoire (`decoders/console.rs` + `apollo/`)
- **Dreamcast** : `.vms`, `.vmu`, `.dci`
- **Sega Saturn** : `.bup`, `.sro`, images mémoire Saturn
- **PlayStation 1 & 2** : cartes mémoire complètes `.mcr`/`.mcd`/`.ps2` avec ECC, sauvegardes `.mcs`, `.psx`, `.psu`, `.max`, `.cbs`, `.xps` (dont `.hack` système + slot)
- **PlayStation 3 / PS4 / PSP / PS Vita** : `.psv` v1/v2 (avec re-signature PS3) + **2 400** patchs de sommes de contrôle Apollo prêts à re-signer automatiquement
- **Nintendo DS** : DeSmuME `.dsv`

## 2. Catalogue complet des 679 jeux intégrés (`use_engine::games` + `simple::Spec`)

1. .hack (PlayStation 2)
2. 7 Days to Die
3. A Total War Saga: Thrones of Britannia
4. Abiotic Factor
5. Ace Combat 8: Wings of Theve
6. Advance Wars (GBA, emulator saves)
7. Against the Storm
8. Aliens: Fireteam Elite
9. Alpha Protocol
10. American Truck Simulator
11. Amnesia: The Dark Descent
12. Anno 1800
13. Antimatter Dimensions
14. Assassin's Creed (Ubisoft Connect games)
15. Assassin's Creed Brotherhood
16. Assassin's Creed III Remastered
17. Assassin's Creed IV Black Flag
18. Assassin's Creed Liberation HD
19. Assassin's Creed Odyssey
20. Assassin's Creed Origins
21. Assassin's Creed Revelations
22. Assassin's Creed Rogue
23. Assassin's Creed Syndicate
24. Assassin's Creed Unity
25. ASTLIBRA Revision
26. Astroneer
27. Atelier Firis: The Alchemist and the Mysterious Journey
28. Atelier Ryza 2: Lost Legends & the Secret Fairy
29. Atelier Ryza: Ever Darkness & the Secret Hideout
30. Atelier Sophie: The Alchemist of the Mysterious Book
31. ATOM RPG
32. Atomic Heart
33. Attack on Titan (A.O.T.: Wings of Freedom)
34. Attack on Titan 2
35. Attack on Titan 3 (A.O.T. 3)
36. Avatar: Frontiers of Pandora
37. Axiom Verge
38. Balatro
39. Baldur's Gate 3
40. Baldur's Gate II: Enhanced Edition
41. Baldur's Gate: Enhanced Edition / Siege of Dragonspear
42. BALL x PIT
43. Banjo-Kazooie (N64, emulator saves)
44. Banjo-Tooie (N64, emulator saves)
45. Barotrauma
46. Batman: Arkham City
47. Bayonetta
48. BeamNG.drive
49. Big Ambitions
50. BioShock Infinite
51. BioShock Remastered / BioShock 2 Remastered
52. Bitburner
53. Black Mesa
54. Black Myth: Wukong
55. Blasphemous
56. Bloodborne (PS4, decrypted saves)
57. Bloodstained: Ritual of the Night
58. Borderlands (2009) and Borderlands Game of the Year Enhanced
59. Borderlands 2
60. Borderlands 3
61. Borderlands 4
62. Borderlands: The Pre-Sequel
63. Bounty of One
64. Bravely Default II
65. Brotato
66. Bug Fables: The Everlasting Sapling
67. Cairn
68. Car Mechanic Simulator 2018
69. Car Mechanic Simulator 2021
70. Castle Flipper
71. Castlevania: Aria of Sorrow (GBA, emulator saves)
72. Castlevania: Symphony of the Night (PlayStation)
73. Cat Goes Fishing
74. Cave Story+
75. Celeste
76. Chef: A Restaurant Tycoon Game
77. Chronicon
78. Chrono Cross (PlayStation)
79. Chrono Trigger (SNES, emulator saves)
80. Civilization IV: Beyond the Sword
81. Civilization V
82. Civilization VI
83. Clair Obscur: Expedition 33
84. Clicker Heroes
85. CloverPit
86. Control
87. Cookie Clicker
88. Core Keeper
89. Craftopia
90. Crash Bandicoot (PlayStation)
91. Crash Team Racing (PlayStation)
92. Crisis Core: Final Fantasy VII Reunion
93. CrossCode
94. Crusader Kings II
95. Crusader Kings III
96. Cult of the Lamb
97. Cuphead
98. Cyberdimension Neptunia: 4 Goddesses Online
99. Cyberpunk 2077
100. Dakar Desert Rally
101. Dark Souls II: Scholar of the First Sin
102. Dark Souls III
103. Dark Souls Remastered
104. Dark Souls: Prepare to Die Edition
105. Darkest Dungeon
106. Darkest Dungeon II
107. Darksiders Genesis
108. Darkwood
109. Dave the Diver
110. Dead Cells
111. Dead Island
112. Dead Island: Riptide
113. Dead or Alive 2 (PlayStation 2)
114. Dead Rising
115. Dead Rising 2
116. Dead Rising 2: Off the Record
117. Dead Rising 3
118. Dead Rising Deluxe Remaster
119. Dead Space 2
120. Death Must Die
121. Death Stranding (Director's Cut)
122. Death Stranding 2: On the Beach
123. Deathloop
124. Deep Rock Galactic
125. Deep Rock Galactic: Survivor
126. Deltarune
127. Deltatraveler
128. Destroy All Humans! (2020)
129. Deus Ex (2000)
130. Deus Ex: Human Revolution
131. Deus Ex: Mankind Divided
132. Devil May Cry (PlayStation 2)
133. Devil May Cry 5
134. Devil May Cry HD Collection (Devil May Cry 1)
135. Diablo II (Lord of Destruction 1.10+)
136. Diablo II: Resurrected
137. Disco Elysium
138. Disgaea PC
139. Dishonored
140. Dishonored 2 / Death of the Outsider
141. Divinity: Original Sin 2 Definitive Edition
142. Divinity: Original Sin Enhanced Edition
143. Don't Starve
144. Don't Starve Together
145. Donkey Kong 64 (N64, emulator saves)
146. DOOM Eternal
147. Door Kickers
148. Dragon Age II
149. Dragon Age: Origins (and Awakening)
150. Dragon Age: The Veilguard
151. Dragon Ball Xenoverse
152. Dragon Ball Xenoverse 2
153. Dragon Ball Z: Budokai Tenkaichi 2 (PlayStation 2)
154. Dragon Quest Builders 2
155. Dragon Quest VIII (PlayStation 2)
156. Dragon Quest XI S: Echoes of an Elusive Age
157. Dragon's Dogma 2
158. Dragon's Dogma: Dark Arisen
159. Drakensang: River of Time
160. Drakensang: The Dark Eye
161. DREDGE
162. Dying Light
163. Dying Light 2 / The Beast
164. Dynasty Warriors 3: Complete Edition Remastered
165. Dynasty Warriors 4 Hyper
166. Dynasty Warriors 7: Xtreme Legends Definitive Edition
167. Dynasty Warriors 8: Xtreme Legends Complete Edition
168. Earth Defense Force 5
169. Eiyuden Chronicle: Hundred Heroes
170. Elden Ring
171. Elden Ring Nightreign
172. ENDER LILIES: Quietus of the Knights
173. Enderal: Forgotten Stories (Special Edition)
174. Enter the Gungeon
175. Epic Battle Fantasy 5
176. Escape from Duckov
177. Etherlords
178. Euro Truck Simulator 2
179. Europa Universalis III
180. Europa Universalis IV
181. Europa Universalis V
182. EVERSPACE
183. Everspace 2
184. F-Zero X (N64, emulator saves)
185. F1 Manager 2022
186. Fable: The Lost Chapters
187. Factorio
188. Fallout (1997)
189. Fallout 2
190. Fallout 3
191. Fallout 4
192. Fallout Shelter
193. Fallout: New Vegas
194. FANTASIAN Neo Dimension
195. Far Cry (Ubisoft Connect games)
196. Far Cry 4
197. Farming Simulator 15
198. Farming Simulator 17
199. Farming Simulator 19
200. Farming Simulator 22
201. Farming Simulator 25
202. Final Fantasy IX
203. Final Fantasy Pixel Remaster (I-VI)
204. Final Fantasy Resonance
205. Final Fantasy Tactics (PlayStation)
206. Final Fantasy VI (SNES, emulator saves)
207. Final Fantasy VII (2013 Steam)
208. Final Fantasy VII Rebirth
209. Final Fantasy VII Remake Intergrade
210. Final Fantasy VIII (PlayStation)
211. Final Fantasy VIII Remastered
212. Final Fantasy X / X-2 HD Remaster
213. Final Fantasy XIII
214. Final Fantasy XV
215. Final Fantasy XVI
216. Fire Emblem: The Blazing Blade (GBA, emulator saves)
217. Flash and AIR games (.sol saves)
218. Food Truck Simulator
219. For The King
220. Forspoken
221. FTL: Faster Than Light
222. Game Dev Tycoon
223. Gas Station Simulator
224. Gears Tactics
225. Generation Zero
226. Geometry Dash
227. Gestalt: Steam & Cinder
228. Gex 64: Enter the Gecko (N64, emulator saves)
229. Ghost of Tsushima Director's Cut
230. Ghostrunner
231. Gladiator Guild Manager
232. God of War (2018)
233. God of War RagnarÃ¶k
234. Goemon's Great Adventure (N64, emulator saves)
235. Golden Sun (GBA, emulator saves)
236. Golden Sun: The Lost Age (GBA, emulator saves)
237. GoldenEye 007 (N64, emulator saves)
238. Gothic
239. Gothic II
240. Gran Turismo (PlayStation)
241. Grand Theft Auto III
242. Grand Theft Auto IV
243. Grand Theft Auto: San Andreas
244. Grand Theft Auto: Vice City
245. Grandia (PlayStation)
246. Grandia HD Remaster
247. Grandia II (PlayStation 2)
248. Graveyard Keeper
249. GreedFall
250. Green Hell
251. Grim Dawn
252. Hades
253. Hades II
254. Half-Life / Opposing Force / Blue Shift
255. Half-Life 2 / Episode One / Episode Two
256. Half-Life: Alyx
257. Half-Life: Source
258. Hearts of Iron IV
259. Heroes of Might and Magic III
260. High on Life
261. Hitman: Blood Money
262. Hogwarts Legacy
263. Hollow Knight
264. Hollow Knight: Silksong
265. HoloCure - Save the Fans!
266. Horizon Chase Turbo
267. Horizon Forbidden West
268. Horizon Zero Dawn
269. Hotline Miami
270. House Flipper
271. Hunting Simulator 2
272. Hyper Light Drifter
273. Hyperdimension Neptunia Re;Birth1
274. ICARUS
275. ICARUS (account)
276. Icewind Dale: Enhanced Edition
277. Idle Slayer
278. Inscryption
279. Into the Breach
280. Invisible, Inc.
281. Journey to the Savage Planet
282. Judgment
283. Jurassic World Evolution
284. Jurassic World Evolution 2
285. Just Cause 2
286. Kagero: Deception II (PlayStation)
287. Kenshi
288. Kerbal Space Program
289. Kid Icarus: Uprising (3DS, decrypted saves)
290. King Arthur: Knight's Tale
291. Kingdom Come: Deliverance
292. Kingdom Come: Deliverance II
293. Kingdom Hearts (PlayStation 2)
294. Kingdom Hearts Final Mix (1.5+2.5 ReMIX, PC)
295. Kingdom Hearts II (PlayStation 2)
296. Kingdom Hearts II Final Mix (1.5+2.5 ReMIX, PC)
297. Kingdom Hearts III
298. Kingdom Hearts: Chain of Memories (GBA, emulator saves)
299. Kingdom Rush
300. Kingdom Rush 5: Alliance TD
301. Kingdom Rush Frontiers
302. Kingdom Rush Origins
303. Kingdom Rush Vengeance
304. Kingdom Two Crowns
305. Koei Tecmo games (Nioh, Wo Long, Stranger of Paradise)
306. Kunitsu-Gami: Path of the Goddess
307. Last Epoch
308. Legend of Grimrock
309. Legend of Mana
310. Legends of Kingdom Rush
311. LEGO Batman 2: DC Super Heroes
312. LEGO Batman 3: Beyond Gotham
313. LEGO Batman: Legacy of the Dark Knight
314. LEGO Batman: The Videogame
315. LEGO City Undercover
316. LEGO DC Super-Villains
317. LEGO Harry Potter Collection
318. LEGO Harry Potter: Years 1-4
319. LEGO Harry Potter: Years 5-7
320. LEGO Indiana Jones 2: The Adventure Continues
321. LEGO Indiana Jones: The Original Adventures
322. LEGO Jurassic World
323. LEGO Marvel Super Heroes
324. LEGO Marvel Super Heroes 2
325. LEGO Marvel's Avengers
326. LEGO Pirates of the Caribbean
327. LEGO Star Wars II: The Original Trilogy
328. LEGO Star Wars III: The Clone Wars
329. LEGO Star Wars: The Complete Saga
330. LEGO Star Wars: The Force Awakens
331. LEGO Star Wars: The Skywalker Saga
332. LEGO Star Wars: The Video Game
333. LEGO The Hobbit
334. LEGO The Incredibles
335. LEGO The Lord of the Rings
336. LEGO Worlds
337. Lethal Company
338. Lies of P
339. Like a Dragon Gaiden: The Man Who Erased His Name
340. Like a Dragon: Infinite Wealth
341. Like a Dragon: Ishin!
342. Like a Dragon: Pirate Yakuza in Hawaii
343. Lost Judgment
344. Luck be a Landlord
345. Luigi's Mansion (GameCube saves)
346. Mad Max
347. Madden NFL 25 and 26
348. Mafia III: Definitive Edition
349. Magicraft
350. Maneater
351. Mario & Luigi: Dream Team (3DS, decrypted saves)
352. Mario Kart 64 (N64, emulator saves)
353. Mario Kart 7 (3DS, decrypted saves)
354. Marvel's Midnight Suns
355. Marvel's Spider-Man 2
356. Marvel's Spider-Man Remastered
357. Marvel's Spider-Man: Miles Morales
358. Mass Effect (2008)
359. Mass Effect 2
360. Mass Effect 3
361. Mass Effect Legendary Edition (ME1)
362. Mass Effect Legendary Edition (ME2)
363. Mass Effect Legendary Edition (ME3)
364. Mass Effect: Andromeda
365. Master of Orion II
366. Medieval Dynasty
367. Megabonk
368. Metal Gear Solid V: The Phantom Pain
369. Metro 2033 Redux
370. Metro Exodus
371. Metro: Last Light Redux
372. Mewgenics
373. Middle-earth: Shadow of War
374. Minecraft (Java Edition)
375. Minecraft Dungeons
376. Mon Bazou
377. Monster Hunter Rise
378. Monster Hunter Stories 3: Twisted Reflection
379. Monster Hunter Wilds
380. Monster Hunter: World
381. Monster Train 2
382. Moonlighter
383. Mortal Shell
384. Mortal Shell II
385. Mount & Blade: Warband
386. Mutant Year Zero: Road to Eden
387. My Hero One's Justice
388. My Hero One's Justice 2
389. My Summer Car
390. Mystic Quest (SNES, emulator saves)
391. Mystical Ninja Starring Goemon (N64, emulator saves)
392. Necesse
393. Necromunda: Hired Gun
394. Need for Speed: Most Wanted (2005)
395. Need for Speed: Underground 2
396. Neverwinter Nights: Enhanced Edition
397. Ni no Kuni: Wrath of the White Witch Remastered
398. NieR Replicant ver.1.22474487139...
399. NieR:Automata
400. Nine Sols
401. Nioh 2
402. Nioh 3
403. No Man's Sky
404. Noita
405. Nuclear Throne
406. Octopath Traveler
407. Octopath Traveler II
408. Okami HD
409. OMORI
410. One Piece: Pirate Warriors 3
411. One Piece: Pirate Warriors 4
412. Onimusha: Way of the Sword
413. ONINAKI
414. OpenFL and HaxeFlixel games (Haxe saves)
415. OpenTTD
416. OpenXcom (X-COM: UFO Defense)
417. Ori and the Blind Forest
418. Outer Wilds
419. Outward
420. Oxygen Not Included
421. Palworld
422. Paper Mario (N64, emulator saves)
423. Paper Mario: The Thousand-Year Door (GameCube saves)
424. Pathfinder: Kingmaker
425. Pathfinder: Wrath of the Righteous
426. Pathway
427. PAYDAY 2
428. PC Building Simulator
429. Persona 3 Portable
430. Persona 3 Reload
431. Persona 4 Golden
432. Persona 5 Royal
433. Persona 5 Strikers
434. Phantom Blade Zero
435. Phasmophobia
436. Phoenix Wright: Ace Attorney Trilogy
437. Pillars of Eternity
438. Pizza Tower
439. Planescape: Torment: Enhanced Edition
440. Planetbase
441. Plants vs. Zombies (Game of the Year Edition)
442. PlayStation 2 memory cards (PCSX2)
443. PlayStation memory cards (emulators)
444. PokÃ©mon Infinite Fusion
445. Police Simulator: Patrol Officers
446. Potion Craft: Alchemist Simulator
447. Pragmata
448. Prey (2017)
449. Prison Architect
450. Project Warlock
451. Project Zomboid
452. Quasimorph
453. R.E.P.O.
454. Raft
455. Rain World
456. Rayman (PlayStation)
457. Ready or Not
458. Red Dead Redemption
459. Red Dead Redemption 2
460. Remnant 2
461. Ren'Py visual novels
462. Resident Evil (PlayStation)
463. Resident Evil 2 (2019)
464. Resident Evil 3 (2020)
465. Resident Evil 4 (2023)
466. Resident Evil 5
467. Resident Evil 7: Biohazard
468. Resident Evil Requiem
469. Resident Evil Village
470. RimWorld
471. Rise of the Tomb Raider
472. Risk of Rain 2
473. Risk of Rain Returns
474. Road 96
475. Road Redemption
476. Roboquest
477. Rogue Legacy
478. Rogue Legacy 2
479. RollerCoaster Tycoon
480. RollerCoaster Tycoon 2
481. RPG Maker MV / MZ games
482. RPG Maker XP games
483. Rune Factory 4 Special
484. S.T.A.L.K.E.R.: Call of Pripyat
485. S.T.A.L.K.E.R.: Clear Sky
486. S.T.A.L.K.E.R.: Shadow of Chernobyl
487. Saints Row IV
488. Saints Row: The Third (and Remastered)
489. Salt and Sanctuary
490. Samurai Warriors 2
491. Samurai Warriors 4-II
492. Samurai Warriors 5
493. Satellite Reign
494. Satisfactory
495. Schedule I
496. Sea of Stars
497. Secret of Mana (SNES, emulator saves)
498. Sekiro: Shadows Die Twice
499. Shadow of the Tomb Raider
500. Shadow Warrior 2
501. Shape of Dreams
502. Shin Megami Tensei: Lucifer's Call (PlayStation 2)
503. Sid Meier's Civilization VII
504. Silent Hill (PlayStation)
505. Single Player Tarkov (SPT)
506. Skyrim (Special / Anniversary Edition)
507. Slay the Spire
508. Slay the Spire 2
509. Sleeping Dogs: Definitive Edition
510. Slime Rancher
511. SnowRunner
512. Sonic Adventure 2
513. Sonic Mania
514. Sons of the Forest
515. Space Engineers
516. Space Haven
517. Spiritfarer
518. Split Fiction
519. Stacklands
520. Star Wars Jedi: Fallen Order
521. Star Wars Jedi: Survivor
522. Star Wars: Knights of the Old Republic
523. Star Wars: Knights of the Old Republic II \u{2013} The Sith Lords
524. Starbound
525. Stardew Valley
526. Stellar Blade
527. Stellaris
528. Stoneshard
529. Stormworks: Build and Rescue
530. Stranded Deep
531. Street Fighter 6
532. Streets of Rogue
533. Subnautica
534. Subnautica 2
535. Subnautica: Below Zero
536. Suikoden I & II HD Remaster
537. Super Kirby Clash (3DS, decrypted saves)
538. Super Mario 64 (N64, emulator saves)
539. Super Mario Galaxy (Wii, decrypted GameData.bin)
540. Super Mario Galaxy 2 (Wii, decrypted GameData.bin)
541. Super Mario RPG: Legend of the Seven Stars (SNES, emulator saves)
542. Super Mario Sunshine (GameCube saves)
543. Super Metroid (SNES, emulator saves)
544. Super Smash Bros. (N64, emulator saves)
545. Super Smash Bros. Melee (GameCube saves)
546. Super Smash Bros. Ultimate (Switch)
547. Supermarket Simulator
548. Supraland
549. Sword Art Online: Fatal Bullet
550. Tales of Symphonia
551. Tales of Vesperia: Definitive Edition
552. Tavern Master
553. Team Kirby Clash Deluxe (3DS, decrypted saves)
554. Teardown
555. Tekken (PlayStation)
556. Tekken 2 (PlayStation)
557. Tekken 3 (PlayStation)
558. Terra Invicta
559. Terraria (characters)
560. Terraria (worlds)
561. The Banner Saga 3
562. The Binding of Isaac: Rebirth
563. The Bouncer (PlayStation 2)
564. The Elder Scrolls II: Daggerfall (Daggerfall Unity)
565. The Elder Scrolls III: Morrowind
566. The Elder Scrolls IV: Oblivion
567. The Elder Scrolls IV: Oblivion Remastered
568. The Evil Within
569. The Forest
570. The Legend of Heroes: Trails in the Sky the 3rd
571. The Legend of Heroes: Trails of Cold Steel
572. The Legend of Heroes: Trails of Cold Steel III
573. The Legend of Heroes: Trails of Cold Steel IV
574. The Legend of Zelda: A Link to the Past (SNES, emulator saves)
575. The Legend of Zelda: Breath of the Wild
576. The Legend of Zelda: Majora's Mask (N64 and GameCube saves)
577. The Legend of Zelda: Ocarina of Time (N64 and GameCube saves)
578. The Legend of Zelda: Oracle of Ages (Game Boy Color, emulator saves)
579. The Legend of Zelda: Oracle of Seasons (Game Boy Color, emulator saves)
580. The Legend of Zelda: Tears of the Kingdom
581. The Legend of Zelda: The Minish Cap (Game Boy Advance, emulator saves)
582. The Legend of Zelda: The Wind Waker (GameCube saves)
583. The Legend of Zelda: Twilight Princess (GameCube saves)
584. The Long Dark
585. The Long Drive
586. The Messenger
587. The Planet Crafter
588. The Sims (2000) / The Sims Legacy Collection
589. The Sims 2 / The Sims 2 Legacy Collection
590. The Sims 3
591. The Sims 4
592. The Witcher 2: Assassins of Kings
593. The Witcher 3
594. theHunter: Call of the Wild
595. Thief Simulator
596. Thymesia
597. Timberborn
598. Tiny Tina's Wonderlands
599. Titan Quest Anniversary Edition
600. Titan Quest II
601. Titan Quest II (skills)
602. Tokyo Xtreme Racer (2025)
603. Tomb Raider (2013)
604. Tony Hawk's Skateboarding (PlayStation)
605. Tooth and Tail
606. Torchlight II
607. Torchlight III
608. Total War Saga: Troy
609. Total War: Attila
610. Total War: ROME II
611. Total War: SHOGUN 2
612. Total War: THREE KINGDOMS
613. Total War: Warhammer
614. Total War: Warhammer II
615. Touhou Luna Nights
616. Touhou Mystia's Izakaya
617. Trails in the Sky 1st Chapter
618. Trails to Azure / Ao no Kiseki KAI
619. Travellers Rest
620. Trials of Mana
621. TUNIC
622. Tyranny
623. ULTRAKILL
624. Underrail
625. Undertale
626. Undertale Yellow
627. Unity games (PlayerPrefs)
628. Valheim (characters)
629. Vampire Survivors
630. Vampire: The Masquerade - Bloodlines
631. Victoria 3
632. Vikings: Wolves of Midgard
633. Vintage Story
634. Voices of the Void
635. Wandering Sword
636. Warhammer 40,000: Mechanicus
637. Warhammer 40,000: Rogue Trader
638. Warm Snow
639. Warriors All-Stars
640. Warriors Orochi
641. Warriors Orochi 3 Ultimate Definitive Edition
642. Warriors Orochi 4
643. Wasteland 2
644. Wasteland 3
645. Watch Dogs
646. Watch Dogs 2
647. West of Loathing
648. Wizard of Legend
649. Wolcen: Lords of Mayhem
650. Workshop Simulator
651. World of Horror
652. World War Z (and Aftermath)
653. WorldBox - God Simulator
654. Wreckfest
655. WWE 2K Battlegrounds
656. X Rebirth
657. X-COM: Terror from the Deep (original saves)
658. X-COM: UFO Defense (original saves)
659. X4: Foundations
660. Xbox app / PC Game Pass saves (any game)
661. XCOM 2
662. XCOM 2: War of the Chosen
663. XCOM: Chimera Squad
664. XCOM: Enemy Unknown / Enemy Within
665. Xenoblade Chronicles 3 (Switch, emulator saves)
666. Xenonauts
667. Yakuza 0
668. Yakuza 3 Remastered
669. Yakuza 4 Remastered
670. Yakuza 5 Remastered
671. Yakuza 6: The Song of Life
672. Yakuza Kiwami
673. Yakuza Kiwami 2
674. Yakuza Kiwami 3 & Dark Ties
675. Yakuza: Like a Dragon
676. Youtubers Life
677. Ys VIII: Lacrimosa of DANA
678. Ys: The Oath in Felghana
679. Yu-Gi-Oh! Legacy of the Duelist
