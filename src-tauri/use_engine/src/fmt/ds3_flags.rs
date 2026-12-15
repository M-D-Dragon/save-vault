//! Dark Souls III event flags for bosses and bonfires: (name, byte from the start of the
//! slot's event flags, bits that make it true), from alfizari's Dark-Souls-3-Save-Editor
//! (MIT, Copyright (c) 2024 Ahmed). A bonfire entry covers every bonfire of an area. Names in
//! the DLC lists end in "(DLC)".

/// Bosses, in the order of the game. The mask is every bit the game sets with the kill.
pub const BOSSES: &[(&str, u32, u16)] = &[
    ("Iudex Gundyr", 23254, 0xE0),
    ("Vordt of the Boreal Valley", 4054, 0xC0),
    ("Curse-Rotted Greatwood", 6614, 0xC0),
    ("Crystal Sage", 11736, 0x28),
    ("Abyss Watchers", 11734, 0xC0),
    ("High Lord Wolnir", 20694, 0xC0),
    ("Oceiros, the Consumed King (pt1)", 4051, 0x42),
    ("Oceiros, the Consumed King (pt2)", 4058, 0x02),
    ("Dancer of the Boreal Valley", 4059, 0x20),
    ("Deacons of the Deep", 15574, 0xC0),
    ("Old Demon King", 20691, 0x02),
    ("Yhorm the Giant", 21974, 0xC0),
    ("Pontiff Sulyvahn", 19416, 0x20),
    ("Aldrich, Devourer of Gods", 19414, 0x80),
    ("Dragonslayer Armour", 5334, 0x80),
    ("Nameless King", 9176, 0x21),
    ("Twin Princes", 14291, 0x03),
    ("Champion Gundyr", 23251, 0x03),
    ("Soul of Cinder", 24534, 0xC0),
    ("Champion's Gravetender (DLC)", 25815, 0x0C),
    ("Father Ariandel and Sister Friede (DLC)", 25814, 0xC0),
    ("Halflight, Spear of the Church (DLC)", 30934, 0xC0),
    ("Darkeater Midir (DLC)", 30936, 0x30),
    ("Slave Knight Gael (DLC)", 32214, 0xC0),
    ("Demon Prince (DLC)", 29654, 0x80),
];

/// Bonfires by area (the two story entries of the source are left out). A mask above 0xFF spans two bytes (little-endian).
pub const BONFIRES: &[(&str, u32, u16)] = &[
    ("Cemetery of Ash", 23154, 0xF8),
    ("High Wall of Lothric", 3953, 0xEC40),
    ("Undead Settlement", 6514, 0xF8),
    ("Road of Sacrifices", 11633, 0xFF80),
    ("Archdragon Peak", 9074, 0xF0),
    ("Kiln of the First Flame", 24434, 0xE0),
    ("Catacombs of Carthus", 20594, 0xFA),
    ("Irithyll of the Boreal Valley", 19313, 0xFF80),
    ("The Dreg Heap", 29554, 0xF0),
    ("Irithyll Dungeon", 21874, 0xE0),
    ("Cathedral of the Deep", 15474, 0xF0),
    ("Lothric Castle", 5234, 0xE0),
    ("Grand Archives", 14194, 0xC0),
    ("Painted World of Ariandel (DLC)", 25714, 0xFF),
    ("The Ringed City (DLC)", 30834, 0xFC),
    ("Filianore's Rest & Slave Knight Gael (DLC)", 32114, 0xC0),
];
