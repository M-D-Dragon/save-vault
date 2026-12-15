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
- **Référence `Lucasifium/universal-save-editor` (`GAMES.md`)** : **589 entrées** (576 titres uniques documentés ; le reste des « 670+ » jeux vient des variantes régionales/remasters/consoles et de la base Apollo).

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

## 2. Liste complète des 576 titres de `GAMES.md` (`Lucasifium/universal-save-editor`)

1. .hack (PlayStation 2)
2. A Total War Saga: Thrones of Britannia
3. ASTLIBRA Revision
4. ATOM RPG
5. Advance Wars
6. Aliens: Fireteam Elite
7. Alpha Protocol
8. American Truck Simulator
9. Amnesia: The Dark Descent
10. Anno 1800
11. Antimatter Dimensions
12. Assassin's Creed Brotherhood
13. Assassin's Creed III Remastered
14. Assassin's Creed IV Black Flag
15. Assassin's Creed Liberation HD
16. Assassin's Creed Odyssey
17. Assassin's Creed Origins
18. Assassin's Creed Revelations
19. Assassin's Creed Rogue
20. Assassin's Creed Syndicate
21. Assassin's Creed Unity
22. Atelier Firis: The Alchemist and the Mysterious Journey
23. Atelier Ryza 2: Lost Legends & the Secret Fairy
24. Atelier Ryza: Ever Darkness & the Secret Hideout
25. Atelier Sophie: The Alchemist of the Mysterious Book
26. Atomic Heart
27. Attack on Titan (A.O.T.: Wings of Freedom)
28. Attack on Titan 2
29. Attack on Titan 3 (A.O.T. 3)
30. Axiom Verge
31. BALL x PIT
32. Balatro
33. Baldur's Gate 3
34. Banjo-Kazooie
35. Banjo-Tooie
36. Barotrauma
37. Batman: Arkham City
38. Bayonetta
39. BeamNG.drive
40. Big Ambitions
41. BioShock Infinite
42. Bitburner
43. Black Mesa
44. Black Myth: Wukong
45. Blasphemous
46. Bloodborne
47. Borderlands (2009) and Borderlands Game of the Year Enhanced
48. Borderlands 2
49. Borderlands 3
50. Borderlands 4
51. Borderlands: The Pre-Sequel
52. Bravely Default II
53. Bug Fables: The Everlasting Sapling
54. Cairn (Story and On the Trail)
55. Car Mechanic Simulator 2018
56. Car Mechanic Simulator 2021
57. Castlevania: Aria of Sorrow
58. Castlevania: Symphony of the Night
59. Cat Goes Fishing
60. Cave Story+
61. Celeste
62. Chef: A Restaurant Tycoon Game
63. Chrono Cross (PlayStation)
64. Chrono Trigger (SNES, emulator `.srm` saves)
65. Civilization IV: Beyond the Sword
66. Civilization VI
67. Clair Obscur: Expedition 33
68. Clicker Heroes
69. Cookie Clicker
70. Core Keeper
71. Crash Bandicoot (PlayStation)
72. Crash Team Racing (PlayStation)
73. CrossCode
74. Crusader Kings II
75. Cult of the Lamb
76. Cuphead
77. Cyberdimension Neptunia: 4 Goddesses Online
78. Cyberpunk 2077
79. DREDGE
80. Dakar Desert Rally
81. Dark Souls: Prepare to Die Edition
82. Darkest Dungeon
83. Darksiders Genesis
84. Darkwood
85. Dave the Diver
86. Dead Island
87. Dead Island: Riptide
88. Dead Rising
89. Dead Rising 2
90. Dead Rising 2: Off the Record
91. Dead Space 2
92. Dead or Alive 2 (PlayStation 2)
93. Death Must Die
94. Death Stranding (Director's Cut)
95. Death Stranding 2: On the Beach
96. Deathloop
97. Deep Rock Galactic
98. Deep Rock Galactic: Survivor
99. Deltarune
100. Deltatraveler
101. Destroy All Humans! (2020)
102. Deus Ex (2000)
103. Deus Ex: Mankind Divided
104. Devil May Cry (PlayStation 2)
105. Devil May Cry 5
106. Devil May Cry HD Collection (Devil May Cry 1)
107. Diablo II, Diablo II: Resurrected
108. Disco Elysium
109. Disgaea PC
110. Dishonored
111. Dishonored 2
112. Divinity: Original Sin 2 Definitive Edition
113. Divinity: Original Sin Enhanced Edition
114. Don't Starve
115. Don't Starve Together
116. Donkey Kong 64
117. Door Kickers
118. Dragon Age II
119. Dragon Age: Origins, Awakening
120. Dragon Age: The Veilguard
121. Dragon Ball Xenoverse 2
122. Dragon Ball Z: Budokai Tenkaichi 2 (PlayStation 2)
123. Dragon Quest Builders 2
124. Dragon Quest VIII (PlayStation 2)
125. Dragon Quest XI S: Echoes of an Elusive Age
126. Dragon's Dogma 2
127. Dragon's Dogma: Dark Arisen
128. Drakensang: River of Time
129. Drakensang: The Dark Eye
130. Dying Light
131. Dying Light 2 / The Beast
132. Dynasty Warriors 4 Hyper
133. Dynasty Warriors 7: Xtreme Legends Definitive Edition
134. Dynasty Warriors 8: Xtreme Legends Complete Edition
135. ENDER LILIES: Quietus of the Knights
136. EVERSPACE
137. Earth Defense Force 5
138. Elden Ring Nightreign
139. Elden Ring, Dark Souls III / II / I
140. Enter the Gungeon
141. Epic Battle Fantasy 5
142. Escape from Duckov
143. Etherlords
144. Euro Truck Simulator 2
145. Europa Universalis III
146. Europa Universalis IV
147. Everspace 2
148. F-Zero X
149. F1 Manager 2022
150. FTL: Faster Than Light
151. Fable: The Lost Chapters
152. Factorio
153. Fallout 3
154. Fallout Shelter
155. Fallout, Fallout 2
156. Fallout: New Vegas
157. Far Cry 4
158. Final Fantasy IX (Steam)
159. Final Fantasy Pixel Remaster (I–VI, PC)
160. Final Fantasy Resonance
161. Final Fantasy Tactics
162. Final Fantasy VI (SNES, emulator `.srm` saves)
163. Final Fantasy VII (PC / 2013 Steam)
164. Final Fantasy VII Rebirth
165. Final Fantasy VII Remake (Intergrade)
166. Final Fantasy VIII (PlayStation)
167. Final Fantasy X (HD Remaster, PC)
168. Final Fantasy X-2 (HD Remaster, PC)
169. Final Fantasy XIII
170. Final Fantasy XV (Windows Edition)
171. Final Fantasy XVI (PC)
172. Fire Emblem: The Blazing Blade
173. Food Truck Simulator
174. For The King
175. Gas Station Simulator
176. Gears Tactics
177. Generation Zero
178. Geometry Dash
179. Gex 64: Enter the Gecko
180. Ghost of Tsushima Director's Cut
181. Ghostrunner
182. Gladiator Guild Manager
183. God of War (2018)
184. God of War Ragnarök
185. Goemon's Great Adventure
186. Golden Sun
187. Golden Sun: The Lost Age
188. GoldenEye 007
189. Gran Turismo (PlayStation)
190. Grand Theft Auto III
191. Grand Theft Auto IV
192. Grand Theft Auto: San Andreas
193. Grand Theft Auto: Vice City
194. Grandia (PlayStation)
195. Grandia HD Remaster
196. Grandia II (PlayStation 2)
197. Graveyard Keeper
198. GreedFall
199. Green Hell
200. Grim Dawn
201. Hades, Hades II
202. Half-Life / Opposing Force / Blue Shift
203. Half-Life 2 / Episode One / Episode Two
204. Half-Life: Alyx
205. Half-Life: Source
206. Hearts of Iron IV
207. Heroes of Might and Magic III
208. High on Life
209. Hitman: Blood Money
210. Hogwarts Legacy
211. Hollow Knight
212. Hollow Knight: Silksong
213. HoloCure - Save the Fans!
214. Horizon Chase Turbo
215. Horizon Forbidden West
216. Horizon Zero Dawn
217. Hotline Miami
218. House Flipper
219. Hunting Simulator 2
220. Hyper Light Drifter
221. Hyperdimension Neptunia Re;Birth1
222. ICARUS
223. Icewind Dale: Enhanced Edition
224. Inscryption
225. Into the Breach
226. Invisible, Inc.
227. Journey to the Savage Planet
228. Judgment
229. Jurassic World Evolution
230. Jurassic World Evolution 2
231. Just Cause 2
232. Kenshi
233. Kerbal Space Program
234. Kid Icarus: Uprising
235. King Arthur: Knight's Tale
236. Kingdom Come: Deliverance
237. Kingdom Come: Deliverance II
238. Kingdom Hearts (PlayStation 2)
239. Kingdom Hearts Final Mix (1.5+2.5 ReMIX, PC)
240. Kingdom Hearts II (PlayStation 2)
241. Kingdom Hearts II Final Mix (1.5+2.5 ReMIX, PC)
242. Kingdom Hearts III (PC)
243. Kingdom Hearts: Chain of Memories
244. Kingdom Rush
245. Kingdom Rush 5: Alliance TD
246. Kingdom Rush Frontiers
247. Kingdom Rush Origins
248. Kingdom Rush Vengeance
249. LEGO Batman 2: DC Super Heroes
250. LEGO Batman 3: Beyond Gotham
251. LEGO Batman: Legacy of the Dark Knight
252. LEGO Batman: The Videogame
253. LEGO City Undercover
254. LEGO DC Super-Villains
255. LEGO Harry Potter: Years 1-4
256. LEGO Harry Potter: Years 5-7
257. LEGO Indiana Jones 2: The Adventure Continues
258. LEGO Indiana Jones: The Original Adventures
259. LEGO Jurassic World
260. LEGO Marvel Super Heroes
261. LEGO Marvel Super Heroes 2
262. LEGO Pirates of the Caribbean
263. LEGO Star Wars II: The Original Trilogy
264. LEGO Star Wars III: The Clone Wars
265. LEGO Star Wars: The Complete Saga
266. LEGO Star Wars: The Force Awakens
267. LEGO Star Wars: The Skywalker Saga
268. LEGO Star Wars: The Video Game
269. LEGO The Hobbit
270. LEGO The Incredibles
271. LEGO The Lord of the Rings
272. Last Epoch
273. Legend of Grimrock
274. Legend of Mana
275. Legends of Kingdom Rush
276. Lethal Company
277. Lies of P
278. Like a Dragon Gaiden
279. Like a Dragon: Ishin!
280. Lost Judgment, Infinite Wealth, Pirate Yakuza (Dragon Engine)
281. Luck be a Landlord
282. Luigi's Mansion
283. Mad Max
284. Madden NFL 25 and 26
285. Mafia III: Definitive Edition
286. Magicraft
287. Maneater
288. Mario & Luigi: Dream Team
289. Mario Kart 64
290. Mario Kart 7
291. Marvel's Midnight Suns
292. Mass Effect (2008) and Legendary Edition ME1
293. Mass Effect 2, Mass Effect 3 (original and Legendary Edition)
294. Mass Effect: Andromeda
295. Master of Orion II
296. Medieval Dynasty
297. Metal Gear Solid V: The Phantom Pain
298. Metro 2033 / Last Light Redux, Exodus
299. Mewgenics
300. Middle-earth: Shadow of War
301. Minecraft (`level.dat`, `playerdata/<uuid>.dat`)
302. Minecraft Dungeons
303. Mon Bazou
304. Monster Hunter Rise
305. Monster Hunter Wilds
306. Monster Hunter: World
307. Monster Train 2
308. Moonlighter
309. Mortal Shell
310. Mortal Shell II
311. Mount & Blade: Warband
312. Mutant Year Zero: Road to Eden
313. My Hero One's Justice
314. My Hero One's Justice 2
315. My Summer Car
316. Mystic Quest (SNES, emulator `.srm` saves)
317. Mystical Ninja Starring Goemon
318. Necesse
319. Necromunda: Hired Gun
320. Need for Speed: Most Wanted (2005)
321. Need for Speed: Underground 2
322. Neverwinter Nights: Enhanced Edition
323. Ni no Kuni: Wrath of the White Witch Remastered
324. NieR Replicant ver.1.22474487139...
325. NieR:Automata
326. Nine Sols
327. Nioh 2
328. Nioh 3
329. No Man's Sky
330. Noita
331. Nuclear Throne
332. OMORI
333. Octopath Traveler, Octopath Traveler II
334. Older LEGO games (TT Games: Harry Potter Collection, Marvel's Avengers, Worlds)
335. One Piece: Pirate Warriors 3
336. One Piece: Pirate Warriors 4
337. Onimusha: Way of the Sword
338. OpenTTD
339. OpenXcom (X-COM: UFO Defense)
340. Ori and the Blind Forest
341. Outer Wilds
342. Outward
343. Oxygen Not Included
344. PAYDAY 2
345. PC Building Simulator
346. Palworld
347. Paper Mario
348. Paper Mario: The Thousand-Year Door
349. Pathfinder: Kingmaker, Wrath of the Righteous
350. Pathway
351. Persona 3 Portable (PC)
352. Persona 3 Reload
353. Persona 4 Golden (PC)
354. Persona 5 Royal (PC)
355. Persona 5 Strikers
356. Phantom Blade Zero
357. Phasmophobia
358. Phoenix Wright: Ace Attorney Trilogy
359. Pillars of Eternity
360. Pizza Tower
361. Planescape: Torment: Enhanced Edition
362. Planetbase
363. Plants vs. Zombies (Game of the Year Edition)
364. Pokémon (Gen IV–IX: Diamond/Pearl/Platinum/HeartGold/SoulSilver, Black/White and Black 2/White 2, X/Y, Omega Ruby/Alpha Sapphire, Sun/Moon and Ultra Sun/Ultra Moon, Sword/Shield, Scarlet/Violet)
365. Pokémon (Gen I–III)
366. Pokémon Infinite Fusion
367. Police Simulator: Patrol Officers
368. Potion Craft: Alchemist Simulator
369. Pragmata
370. Prison Architect
371. Project Warlock
372. Project Zomboid
373. R.E.P.O.
374. RPG Maker MV / MZ
375. RPG Maker XP games
376. Raft
377. Rain World
378. Rayman (PlayStation)
379. Ready or Not
380. Red Dead Redemption (PC; the PS4 and Switch release uses the same format)
381. Red Dead Redemption 2 (PC, story mode)
382. Ren'Py visual novels
383. Resident Evil (PlayStation)
384. Resident Evil 2 (2019)
385. Resident Evil 3 (2020)
386. Resident Evil 4 (2023)
387. Resident Evil 5
388. Resident Evil 7: Biohazard
389. Resident Evil Requiem (and RE Engine games with the same layout)
390. Resident Evil Village
391. RimWorld
392. Risk of Rain 2
393. Road 96
394. Road Redemption
395. Roboquest
396. Rogue Legacy
397. RollerCoaster Tycoon
398. RollerCoaster Tycoon 2
399. Rune Factory 4 Special (PC, extracted Switch)
400. S.T.A.L.K.E.R. (Shadow of Chernobyl, Clear Sky, Call of Pripyat)
401. Saints Row IV
402. Saints Row: The Third (and Remastered)
403. Salt and Sanctuary
404. Samurai Warriors 2
405. Samurai Warriors 4-II
406. Samurai Warriors 5
407. Satellite Reign
408. Satisfactory
409. Schedule I
410. Sea of Stars
411. Secret of Mana (SNES, emulator `.srm` saves)
412. Sekiro
413. Shadow Warrior 2
414. Shape of Dreams
415. Shin Megami Tensei: Lucifer's Call (PlayStation 2)
416. Silent Hill (PlayStation)
417. Single Player Tarkov (SPT)
418. Skyrim, Fallout 4
419. Slay the Spire
420. Slay the Spire 2
421. Sleeping Dogs: Definitive Edition
422. Slime Rancher
423. SnowRunner
424. Sonic Adventure 2
425. Sonic Mania
426. Sons of the Forest
427. Space Engineers
428. Space Haven
429. Spiritfarer
430. Split Fiction
431. Stacklands
432. Star Wars Jedi: Fallen Order
433. Star Wars Jedi: Survivor
434. Star Wars: Knights of the Old Republic
435. Star Wars: Knights of the Old Republic II
436. Starbound
437. Stardew Valley
438. Stellar Blade
439. Stellaris
440. Stoneshard
441. Stormworks: Build and Rescue
442. Stranded Deep
443. Streets of Rogue
444. Subnautica 2
445. Subnautica, Below Zero
446. Super Kirby Clash
447. Super Mario 64
448. Super Mario Galaxy
449. Super Mario Galaxy 2
450. Super Mario RPG: Legend of the Seven Stars
451. Super Mario Sunshine
452. Super Metroid
453. Super Smash Bros.
454. Super Smash Bros. Melee
455. Super Smash Bros. Ultimate
456. Supermarket Simulator
457. Supraland
458. Sword Art Online: Fatal Bullet
459. TUNIC
460. Tales of Symphonia
461. Tales of Vesperia: Definitive Edition
462. Tavern Master
463. Team Kirby Clash Deluxe
464. Teardown
465. Tekken (PlayStation)
466. Tekken 2 (PlayStation)
467. Tekken 3 (PlayStation)
468. Terra Invicta
469. Terraria (characters)
470. Terraria (worlds)
471. The Banner Saga 3
472. The Binding of Isaac: Rebirth
473. The Bouncer (PlayStation 2)
474. The Elder Scrolls II: Daggerfall (Daggerfall Unity)
475. The Elder Scrolls III: Morrowind
476. The Elder Scrolls IV: Oblivion
477. The Elder Scrolls IV: Oblivion Remastered
478. The Evil Within
479. The Forest
480. The Legend of Heroes: Trails in the Sky the 3rd
481. The Legend of Heroes: Trails of Cold Steel
482. The Legend of Heroes: Trails of Cold Steel III
483. The Legend of Heroes: Trails of Cold Steel IV
484. The Legend of Zelda: A Link to the Past
485. The Legend of Zelda: Breath of the Wild
486. The Legend of Zelda: Majora's Mask
487. The Legend of Zelda: Ocarina of Time
488. The Legend of Zelda: Oracle of Ages and Oracle of Seasons (Game Boy Color, emulator `.sav` saves)
489. The Legend of Zelda: Tears of the Kingdom
490. The Legend of Zelda: The Minish Cap
491. The Legend of Zelda: The Wind Waker
492. The Legend of Zelda: Twilight Princess
493. The Long Drive
494. The Messenger
495. The Planet Crafter
496. The Sims (2000), The Sims Legacy Collection
497. The Sims 2 (incl. Legacy and Ultimate Collection)
498. The Sims 3
499. The Sims 4
500. The Witcher 2: Assassins of Kings
501. The Witcher 3
502. Thief Simulator
503. Thymesia
504. Timberborn
505. Tiny Tina's Wonderlands
506. Titan Quest Anniversary Edition
507. Titan Quest II
508. Tokyo Xtreme Racer (2025)
509. Tony Hawk's Skateboarding (PlayStation)
510. Tooth and Tail
511. Torchlight II
512. Torchlight III
513. Total War: Attila
514. Total War: ROME II
515. Total War: SHOGUN 2
516. Total War: THREE KINGDOMS
517. Total War: Warhammer
518. Total War: Warhammer II, Total War Saga: Troy
519. Touhou Luna Nights
520. Trails in the Sky 1st Chapter (2025)
521. Trails to Azure / Ao no Kiseki KAI
522. Travellers Rest
523. Trials of Mana
524. Tyranny
525. ULTRAKILL
526. Underrail
527. Undertale
528. Undertale Yellow
529. Valheim (characters, profile versions 33 to 47, current game builds included)
530. Vampire Survivors
531. Vampire: The Masquerade - Bloodlines
532. Vikings: Wolves of Midgard
533. Vintage Story
534. Voices of the Void
535. WWE 2K Battlegrounds
536. Wandering Sword
537. Warhammer 40,000: Mechanicus
538. Warhammer 40,000: Rogue Trader
539. Warm Snow
540. Warriors All-Stars
541. Warriors Orochi
542. Warriors Orochi 3 Ultimate Definitive Edition
543. Warriors Orochi 4
544. Wasteland 2
545. Wasteland 3
546. Watch Dogs
547. Watch Dogs 2
548. West of Loathing
549. Wizard of Legend
550. Wolcen: Lords of Mayhem
551. Workshop Simulator
552. World War Z (and Aftermath)
553. World of Horror
554. WorldBox - God Simulator
555. Wreckfest
556. X Rebirth
557. X-COM: Terror from the Deep (original saves)
558. X-COM: UFO Defense (original saves)
559. X4: Foundations
560. XCOM 2
561. XCOM: Enemy Unknown / Within
562. Xenoblade Chronicles 3
563. Xenonauts
564. Yakuza 0
565. Yakuza 3 Remastered
566. Yakuza 4 Remastered
567. Yakuza 5 Remastered
568. Yakuza 6: The Song of Life
569. Yakuza Kiwami
570. Yakuza Kiwami 2, Like a Dragon (Dragon Engine)
571. Yakuza Kiwami 3 & Dark Ties
572. Youtubers Life
573. Ys VIII: Lacrimosa of DANA
574. Ys: The Oath in Felghana
575. Yu-Gi-Oh! Legacy of the Duelist
576. theHunter: Call of the Wild
