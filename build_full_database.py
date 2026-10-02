import json
import re
import time
import os

manifest_path = r'C:\Users\33665\AppData\Local\Temp\ludusavi_manifest.yaml'
target_known_path = r'c:\Users\33665\Desktop\projet\0.0.1-save-vault\save-vault\src-tauri\known_games.json'

KNOWN_EXTS = {
    'sav', 'save', 'sl2', 'ess', 'fos', 'rsav', 'sr', 'savegame', 'zsav', 'rpgsave', 'rmmzsave', 'es3',
    'dat', 'bin', 'bytes', 'nrbf', 'gd', 'nson', 'sol', 'gz', 'zlib', 'b64', 'base64', 'lzstring',
    'sqlite', 'db', 'txt', 'res', 'reg', 'slot', 'profile', 'data', 'state', 'userdata', 'gamesave',
    'sl3', 'co2', 'ini', 'cfg', 'conf', 'xml', 'json', 'ron', 'plist', 'log', 'bak', 'bmp', 'png',
    'jpg', 'jpeg', 'exe', 'dll', 'vdf', 'md5', 'sha', 'sve', 'sav0', 'sav1', 'sav2', 'sav3', 'sav4',
    'sav5', 'sav6', 'sav7', 'sav8', 'sav9', '000', '001', '002', 'asav', 'bsav', 'csav', 'dsav'
}

KNOWN_DIR_NAMES = {
    'saves', 'savegames', 'savedata', 'gamesaves', 'saved', 'profiles',
    'cloud', 'remote', 'local', 'default', 'profile', 'save', 'game', 'backup', 'wgs', 'storage'
}

EXCLUDE_DIR_SEGMENTS = {
    'config', 'configs', 'configuration', 'logs', 'log', 'crash', 'crashes',
    'crashreportclient', 'screenshots', 'screenshot', 'shaders', 'shadercache',
    'cache', 'webcache', 'gpucache', 'isolatedstorage', 'isolated storage', 'user data', 'chenxiang'
}

CONTAINER_PATHS = {
    '{documents}', '{appdata}', '{localappdata}', '{locallow}', '{savedgames}', '{home}', '{programdata}', '{publicdocuments}',
    '{appdata}/renpy', '{appdata}/godot', '{appdata}/godot/app_userdata', '{documents}/my games',
    '{localappdata}/packages', '{documents}/koei', '{documents}/koeitecmo', '{documents}/nbgi',
    '{steam}', '{steam}/userdata'
}

def is_likely_file(segment):
    s = segment.lower()
    if s in KNOWN_DIR_NAMES:
        return False
    if '*' in s:
        return True
    if '.' in s:
        ext = s.split('.')[-1]
        if ext.isdigit():
            return False
        if ext in KNOWN_EXTS:
            return True
        if len(ext) <= 4 and ext.isalpha():
            return True
    if any(pat in s for pat in ('savefile', 'save_file', 'quicksave', 'autosave')):
        return True
    if re.search(r'[-_](?:slot|save|file)[-_]?[0-9]+$', s):
        return True
    return False

def clean_and_convert_path(raw_path):
    p = raw_path.replace('\\', '/').strip().strip('"').strip("'")
    if p.startswith(('/', '~', '$', '%', 'C:', 'c:', 'D:', 'd:', 'E:', 'e:')):
        return None
    if p.startswith('<xdg') or '/Library/' in p or '<home>/.config' in p or '<home>/.local' in p:
        return None
        
    if p.startswith('<root>/userdata'):
        p = '{Steam}/userdata' + p[len('<root>/userdata'):]
    elif p.startswith('<winPublic>'):
        p = '{PublicDocuments}' + p[len('<winPublic>'):]
    elif p.startswith('<winProgramData>'):
        p = '{ProgramData}' + p[len('<winProgramData>'):]
    elif p.startswith('<home>/Saved Games'):
        p = '{SavedGames}' + p[len('<home>/Saved Games'):]
    elif p.startswith('<home>/AppData/LocalLow'):
        p = '{LocalLow}' + p[len('<home>/AppData/LocalLow'):]
    elif p.startswith('<home>/AppData/Roaming'):
        p = '{AppData}' + p[len('<home>/AppData/Roaming'):]
    elif p.startswith('<home>/AppData/Local'):
        p = '{LocalAppData}' + p[len('<home>/AppData/Local'):]
    elif p.startswith('<home>/Documents'):
        p = '{Documents}' + p[len('<home>/Documents'):]
    elif p.startswith('<home>/My Documents'):
        p = '{Documents}' + p[len('<home>/My Documents'):]
    elif p.startswith('<winDocuments>'):
        p = '{Documents}' + p[len('<winDocuments>'):]
    elif p.startswith('<winAppData>'):
        p = '{AppData}' + p[len('<winAppData>'):]
    elif p.startswith('<winLocalAppData>'):
        p = '{LocalAppData}' + p[len('<winLocalAppData>'):]
    elif p.startswith('<home>'):
        p = '{Home}' + p[len('<home>'):]
    else:
        return None

    p = p.replace('<storeUserId>', '*')
    p = p.replace('<osUserName>', '*')
    p = p.replace('<storeGameId>', '*')
    
    parts = [s for s in p.split('/') if s]
    if not parts:
        return None
        
    if parts and (parts[-1] == '**' or is_likely_file(parts[-1])):
        parts.pop()
        
    for seg in parts:
        if seg.lower() in EXCLUDE_DIR_SEGMENTS:
            return None
            
    new_parts = [s for s in parts if s != '**']
    if not new_parts:
        return None
        
    res = '/'.join(new_parts)
    while '//' in res:
        res = res.replace('//', '/')
    res = res.rstrip('/')
    
    token_end = res.find('}')
    if token_end == -1:
        return None
    remainder = res[token_end+1:].strip('/')
    if not remainder:
        return None
        
    norm_res = res.lower()
    if norm_res in CONTAINER_PATHS or norm_res.rstrip('/*') in CONTAINER_PATHS:
        return None
        
    return res

# Curated overrides to strictly honor all user constraints and verified save structures
CURATED_GAMES = {
    'call of the sea': {
        'name': 'Call of the Sea',
        'paths': ['{LocalAppData}/COTS/Saved/SaveGames', '{LocalAppData}/COTS', '{Steam}/userdata/*/1042490/remote'],
        'steamAppId': 1042490
    },
    'the wind road': {
        'name': 'The Wind Road',
        'paths': ['{LocalLow}/JIAYUAN/The Wind Road', '{Documents}/The Wind Road', '{Steam}/userdata/*/1264670/remote'],
        'steamAppId': 1264670
    },
    'bramble: the mountain king': {
        'name': 'Bramble: The Mountain King',
        'paths': ['{LocalAppData}/Bramble_TMK/Saved/SaveGames', '{LocalAppData}/Bramble_TMK', '{Steam}/userdata/*/1623940/remote'],
        'steamAppId': 1623940
    },
    'spider-man: web of shadows': {
        'name': 'Spider-Man: Web of Shadows',
        'paths': ['{Documents}/Activision/Spider-Man Web of Shadows']
    },
    'troublemaker': {
        'name': 'Troublemaker',
        'paths': ['{LocalAppData}/Troublemaker/Saved/SaveGames', '{LocalAppData}/Troublemaker', '{Steam}/userdata/*/1498740/remote'],
        'steamAppId': 1498740
    },
    'rotatex': {
        'name': 'Rotatex',
        'paths': ['{LocalAppData}/Rotatex.win32_steam', '{LocalAppData}/Rotatex', '{Steam}/userdata/*/1069270/remote', '{Steam}/userdata/*/1069270'],
        'steamAppId': 1069270
    },
    'cube runner': {
        'name': 'Cube Runner',
        'paths': ['{LocalLow}/Just1337/Cube Runner', '{LocalLow}/Just1337', '{Steam}/userdata/*/567280/remote', '{Steam}/userdata/*/567280'],
        'steamAppId': 567280
    },
    'tale of immortal': {
        'name': '鬼谷八荒 Tale of Immortal',
        'paths': ['{LocalLow}/guigugame/guigubahuang/Steam/CacheData', '{LocalLow}/guigugame/guigubahuang', '{LocalLow}/guigugame', '{Steam}/userdata/*/1468810/remote', '{Steam}/userdata/*/1468810'],
        'steamAppId': 1468810
    },
    'bloody spell': {
        'name': '嗜血印 Bloody Spell',
        'paths': ['{LocalLow}/shixue/BloodySpell', '{LocalLow}/shixue', '{Steam}/userdata/*/992300/remote', '{Steam}/userdata/*/992300'],
        'steamAppId': 992300
    },
    'immortal life': {
        'name': 'Immortal Life',
        'paths': ['{LocalLow}/YiFang Studio/ImmortalLife/MyImmortalLife', '{LocalLow}/YiFang Studio/ImmortalLife', '{LocalLow}/YiFangStudio/ImmortalLife', '{LocalLow}/YiFang Studio', '{Steam}/userdata/*/1201230/remote', '{Steam}/userdata/*/1201230'],
        'steamAppId': 1201230
    },
    'wizardry variants daphne': {
        'name': 'Wizardry Variants Daphne',
        'paths': ['{LocalLow}/drecom/WizardryVariantsDaphne', '{LocalLow}/drecom', '{Steam}/userdata/*/2379740/remote', '{Steam}/userdata/*/2379740'],
        'steamAppId': 2379740
    },
    'gujian 3': {
        'name': '古剑奇谭三(Gujian3)',
        'paths': ['{Documents}/Gujian3', '{LocalAppData}/Gujian3', '{LocalLow}/GuJian/GuJian3', '{Steam}/userdata/*/994280/remote', '{Steam}/userdata/*/994280'],
        'steamAppId': 994280
    },
    'adventure capitalist': {
        'name': 'AdVenture Capitalist',
        'paths': ['{LocalLow}/Hyper Hippo Productions Ltd_/AdCap!', '{LocalLow}/Hyper Hippo Productions Ltd_/AdVenture Capitalist_', '{Steam}/userdata/*/346900/remote', '{Steam}/userdata/*/346900'],
        'steamAppId': 346900
    },
    'doki doki literature club plus!': {
        'name': 'Doki Doki Literature Club Plus!',
        'paths': ['{LocalLow}/Team Salvato/Doki Doki Literature Club Plus', '{Steam}/userdata/*/1388880/remote'],
        'steamAppId': 1388880
    },
    'brotato': {
        'name': 'Brotato',
        'paths': ['{AppData}/Brotato', '{Steam}/userdata/*/1942280/remote'],
        'steamAppId': 1942280
    },
    'attack on titan 2 - a.o.t.2': {
        'name': 'Attack on Titan 2 - A.O.T.2',
        'paths': ['{Documents}/KoeiTecmo/Attack on Titan2_AOT2/SAVEDATA', '{Steam}/userdata/*/601050/remote'],
        'steamAppId': 601050
    },
    'fairy tail 2': {
        'name': 'FAIRY TAIL 2',
        'paths': ['{Documents}/KoeiTecmo/FAIRY TAIL 2', '{Steam}/userdata/*/3002850/remote'],
        'steamAppId': 3002850
    },
    'yes, your grace': {
        'name': 'Yes, Your Grace',
        'paths': ['{LocalLow}/Brave At Night/Yes, Your Grace', '{LocalLow}/Brave At Night/Yes Your Grace', '{Steam}/userdata/*/1115690/remote'],
        'steamAppId': 1115690
    },
    'upgun': {
        'name': 'UpGun',
        'paths': ['{LocalAppData}/UpGun/Saved/SaveGames', '{LocalAppData}/UpGun', '{Steam}/userdata/*/1575840/remote'],
        'steamAppId': 1575840
    },
    'bloons td 6': {
        'name': 'Bloons TD 6',
        'paths': ['{LocalLow}/Ninja Kiwi/BloonsTD6-Epic', '{LocalLow}/Ninja Kiwi/BloonsTD6', '{Steam}/userdata/*/960090/remote'],
        'steamAppId': 960090
    },
    'europa universalis iv': {
        'name': 'Europa Universalis IV',
        'paths': ['{Documents}/Paradox Interactive/Europa Universalis IV EGS/save games', '{Documents}/Paradox Interactive/Europa Universalis IV/save games', '{Steam}/userdata/*/236850/remote'],
        'steamAppId': 236850
    },
    'botanicula': {
        'name': 'Botanicula',
        'paths': [
            '{AppData}/Amanita-Design.Botanicula',
            '{Documents}/BotaniculaSaves',
            '{Steam}/userdata/*/207690/remote',
            '{Steam}/userdata/*/207690'
        ],
        'steamAppId': 207690
    },
    'machinarium': {
        'name': 'Machinarium',
        'paths': [
            '{AppData}/Machinarium',
            '{AppData}/Machinarium.win32',
            '{Steam}/userdata/*/40700/remote',
            '{Steam}/userdata/*/40700'
        ],
        'steamAppId': 40700
    },
    'samorost 3': {
        'name': 'Samorost 3',
        'paths': [
            '{AppData}/Amanita-Design.Samorost3',
            '{Steam}/userdata/*/421120/remote',
            '{Steam}/userdata/*/421120'
        ],
        'steamAppId': 421120
    },
    'chuchel': {
        'name': 'CHUCHEL',
        'paths': [
            '{AppData}/Amanita-Design.CHUCHEL',
            '{Steam}/userdata/*/711660/remote',
            '{Steam}/userdata/*/711660'
        ],
        'steamAppId': 711660
    },
    'creaks': {
        'name': 'Creaks',
        'paths': [
            '{AppData}/Amanita-Design.Creaks',
            '{Steam}/userdata/*/956030/remote',
            '{Steam}/userdata/*/956030'
        ],
        'steamAppId': 956030
    },
    'happy game': {
        'name': 'Happy Game',
        'paths': [
            '{AppData}/Amanita-Design.HappyGame',
            '{Steam}/userdata/*/1206060/remote',
            '{Steam}/userdata/*/1206060'
        ],
        'steamAppId': 1206060
    },
    'warm snow': {
        'name': 'Warm Snow',
        'paths': [
            '{LocalLow}/BadMudStudio/WarmSnow/Save',
            '{LocalLow}/BadMudStudio/WarmSnow',
            '{Steam}/userdata/*/1296830/remote',
            '{Steam}/userdata/*/1296830'
        ],
        'steamAppId': 1296830
    },
    'celeste': {
        'name': 'Celeste',
        'paths': [
            '{Documents}/Celeste/Saves',
            '{Documents}/Celeste',
            '{Steam}/userdata/*/504230/remote',
            '{Steam}/userdata/*/504230'
        ],
        'steamAppId': 504230
    }
}

def generate_database():
    t0 = time.time()
    games_by_norm = {}

    # Seed with curated games
    for k, v in CURATED_GAMES.items():
        games_by_norm[k] = {
            'name': v['name'],
            'paths': list(v['paths']),
            'steamAppId': v.get('steamAppId')
        }

    with open(manifest_path, 'r', encoding='utf-8') as f:
        current_game_name = None
        current_paths = []
        current_steam_id = None
        in_files = False
        in_steam = False
        current_path_raw = None
        path_tags = []
        path_when_os = []

        def flush_path():
            nonlocal current_path_raw, path_tags, path_when_os
            if not current_path_raw:
                return
            if path_when_os and 'windows' not in path_when_os:
                current_path_raw = None
                path_tags = []
                path_when_os = []
                return
            if path_tags and 'save' not in path_tags and 'config' in path_tags:
                current_path_raw = None
                path_tags = []
                path_when_os = []
                return
            converted = clean_and_convert_path(current_path_raw)
            if converted and converted not in current_paths:
                current_paths.append(converted)
            current_path_raw = None
            path_tags = []
            path_when_os = []

        def flush_game():
            nonlocal current_game_name, current_paths, current_steam_id
            if not current_game_name:
                return
            flush_path()

            # Steam Cloud paths
            if current_steam_id and current_steam_id >= 100:
                cloud_p1 = f"{{Steam}}/userdata/*/{current_steam_id}/remote"
                cloud_p2 = f"{{Steam}}/userdata/*/{current_steam_id}"
                if cloud_p1 not in current_paths:
                    current_paths.append(cloud_p1)
                if cloud_p2 not in current_paths:
                    current_paths.append(cloud_p2)

            if current_paths:
                norm = current_game_name.strip().lower()
                # Do not overwrite curated games
                if norm in CURATED_GAMES:
                    current_game_name = None
                    current_paths = []
                    current_steam_id = None
                    return

                if norm in games_by_norm:
                    existing = games_by_norm[norm]
                    for p in current_paths:
                        if p not in existing['paths']:
                            existing['paths'].append(p)
                    if not existing.get('steamAppId') and current_steam_id:
                        existing['steamAppId'] = current_steam_id
                else:
                    entry = {
                        'name': current_game_name.strip(),
                        'paths': list(current_paths)
                    }
                    if current_steam_id:
                        entry['steamAppId'] = current_steam_id
                    games_by_norm[norm] = entry

            current_game_name = None
            current_paths = []
            current_steam_id = None

        for line in f:
            if line and not line[0].isspace() and not line.startswith('---'):
                flush_game()
                raw_name = line.strip().rstrip(':').strip('"').strip("'")
                current_game_name = raw_name
                in_files = False
                in_steam = False
                continue

            if current_game_name is None:
                continue

            if line.startswith('  files:'):
                flush_path()
                in_files = True
                in_steam = False
            elif line.startswith('  steam:'):
                flush_path()
                in_steam = True
                in_files = False
            elif line.startswith('  ') and not line.startswith('    '):
                flush_path()
                in_files = False
                in_steam = False

            if in_steam:
                if line.startswith('    id:'):
                    try:
                        current_steam_id = int(line.strip().split(':', 1)[1].strip())
                    except:
                        pass

            if in_files:
                if line.startswith('    ') and not line.startswith('      '):
                    flush_path()
                    current_path_raw = line.strip().rstrip(':').strip('"').strip("'")
                elif line.startswith('      '):
                    sub = line.strip()
                    if sub.startswith('- save'):
                        path_tags.append('save')
                    elif sub.startswith('- config'):
                        path_tags.append('config')
                    elif 'os: windows' in sub.lower():
                        path_when_os.append('windows')
                    elif 'os: linux' in sub.lower():
                        path_when_os.append('linux')
                    elif 'os: mac' in sub.lower():
                        path_when_os.append('mac')

        flush_game()

    final_list = list(games_by_norm.values())
    final_list.sort(key=lambda x: x['name'].lower())

    t1 = time.time()
    print(f"Generated {len(final_list)} games in {t1 - t0:.2f}s.")

    with open(target_known_path, 'w', encoding='utf-8') as out:
        json.dump(final_list, out, indent=2, ensure_ascii=False)

    size_mb = os.path.getsize(target_known_path) / (1024 * 1024)
    print(f"Wrote {len(final_list)} games to {target_known_path} ({size_mb:.2f} MB).")

if __name__ == '__main__':
    generate_database()
