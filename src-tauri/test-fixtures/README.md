# Fichiers de test

- `lz_vectors.json` : sorties de `LZString.compressToBase64` (lz-string 1.5, la bibliothèque de RPG Maker) pour vérifier que SaveVault produit exactement les mêmes octets.
- `palworld_player.sav`, `ue4_all_scalars.sav`, `ue5_settings.sav` : vraies sauvegardes Unreal Engine (Palworld en-tête « PlZ », UE4, UE5), copiées du dépôt de test de la crate [`gvas`](https://github.com/localcc/gvas) (licence MIT, © 2022 localcc).

Le conteneur Palworld `PlM` (Oodle) est fabriqué dans les tests (bloc Oodle « non compressé ») : aucun fichier tiers sans licence n'est embarqué.
