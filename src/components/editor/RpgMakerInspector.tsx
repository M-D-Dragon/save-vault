import { useMemo, useState } from "react";
import {
  Coins,
  Users,
  Package,
  ToggleLeft,
  Sparkles,
  Heart,
  Zap,
  TrendingUp,
  Search,
  Plus,
  Sliders,
} from "lucide-react";
import type { Field } from "@/lib/api";
import { useI18n } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { NumberInput } from "@/components/editor/FieldRow";

const keyOf = (path: string[]) => JSON.stringify(path);

export function isRpgMakerSave(fields: Field[]): boolean {
  return fields.some((f) => {
    const root = f.path[0];
    return (
      root === "$gameParty" ||
      root === "$gameActors" ||
      root === "$gameVariables" ||
      root === "$gameSwitches" ||
      root === "$gameSystem"
    );
  });
}

interface RpgMakerInspectorProps {
  fields: Field[];
  edits: Record<string, unknown>;
  onEdit: (path: string[], value: unknown) => void;
  onBulkEdit: (updates: Record<string, unknown>) => void;
}

export function RpgMakerInspector({
  fields,
  edits,
  onEdit,
  onBulkEdit,
}: RpgMakerInspectorProps) {
  const { t } = useI18n();
  const [subTab, setSubTab] = useState<"party" | "actors" | "items" | "variables" | "switches">("party");
  const [varSearch, setVarSearch] = useState("");
  const [switchSearch, setSwitchSearch] = useState("");
  const [newItemId, setNewItemId] = useState("1");
  const [newItemQty, setNewItemQty] = useState(99);

  // Map rapide de tous les champs
  const fieldMap = useMemo(() => {
    const m = new Map<string, Field>();
    for (const f of fields) {
      m.set(keyOf(f.path), f);
    }
    return m;
  }, [fields]);

  const getValue = (path: string[]) => {
    const k = keyOf(path);
    if (k in edits) return edits[k];
    return fieldMap.get(k)?.value;
  };

  // 1. ÉQUIPE & OR
  const goldPath = ["$gameParty", "_gold"];
  const goldValue = Number(getValue(goldPath)) || 0;
  const stepsPath = ["$gameParty", "_steps"];
  const stepsValue = Number(getValue(stepsPath)) || 0;

  // 2. HÉROS / ACTEURS
  // Trouve tous les index d'acteurs dans $gameActors._data
  const actorsList = useMemo(() => {
    const actors: { id: number; name: string; level: number; hp: number; mp: number }[] = [];
    const actorPrefix = ["$gameActors", "_data"];

    for (const f of fields) {
      if (
        f.path[0] === actorPrefix[0] &&
        f.path[1] === actorPrefix[1] &&
        f.path[3] === "_name"
      ) {
        const id = Number(f.path[2]);
        if (!Number.isNaN(id) && id > 0) {
          const name = String(getValue(["$gameActors", "_data", String(id), "_name"]) || `Héros #${id}`);
          const level = Number(getValue(["$gameActors", "_data", String(id), "_level"])) || 1;
          const hp = Number(getValue(["$gameActors", "_data", String(id), "_hp"])) || 0;
          const mp = Number(getValue(["$gameActors", "_data", String(id), "_mp"])) || 0;
          actors.push({ id, name, level, hp, mp });
        }
      }
    }
    return actors.sort((a, b) => a.id - b.id);
  }, [fields, edits, fieldMap]);

  // 3. OBJETS / ITEMS
  // $gameParty._items, _weapons, _armors
  const itemsList = useMemo(() => {
    const items: { category: "items" | "weapons" | "armors"; id: string; qty: number; path: string[] }[] = [];
    for (const f of fields) {
      if (
        f.path[0] === "$gameParty" &&
        (f.path[1] === "_items" || f.path[1] === "_weapons" || f.path[1] === "_armors") &&
        f.path.length === 3
      ) {
        const cat = f.path[1].replace("_", "") as "items" | "weapons" | "armors";
        const id = f.path[2];
        const qty = Number(getValue(f.path)) || 0;
        items.push({ category: cat, id, qty, path: f.path });
      }
    }
    return items;
  }, [fields, edits, fieldMap]);

  // 4. VARIABLES DU JEU
  // $gameVariables._data[i]
  const variablesList = useMemo(() => {
    const vars: { id: number; value: unknown; path: string[] }[] = [];
    for (const f of fields) {
      if (
        f.path[0] === "$gameVariables" &&
        f.path[1] === "_data" &&
        f.path.length === 3
      ) {
        const id = Number(f.path[2]);
        if (!Number.isNaN(id) && id > 0) {
          const val = getValue(f.path);
          vars.push({ id, value: val, path: f.path });
        }
      }
    }
    return vars.sort((a, b) => a.id - b.id);
  }, [fields, edits, fieldMap]);

  // 5. INTERRUPTEURS (SWITCHES)
  // $gameSwitches._data[i]
  const switchesList = useMemo(() => {
    const sws: { id: number; value: boolean; path: string[] }[] = [];
    for (const f of fields) {
      if (
        f.path[0] === "$gameSwitches" &&
        f.path[1] === "_data" &&
        f.path.length === 3
      ) {
        const id = Number(f.path[2]);
        if (!Number.isNaN(id) && id > 0) {
          const val = Boolean(getValue(f.path));
          sws.push({ id, value: val, path: f.path });
        }
      }
    }
    return sws.sort((a, b) => a.id - b.id);
  }, [fields, edits, fieldMap]);

  // Actions groupées RPG Maker
  const handleMaxAllItems = () => {
    const updates: Record<string, unknown> = {};
    for (const item of itemsList) {
      updates[keyOf(item.path)] = 99;
    }
    onBulkEdit(updates);
  };

  const handleLevel99Party = () => {
    const updates: Record<string, unknown> = {};
    for (const a of actorsList) {
      updates[keyOf(["$gameActors", "_data", String(a.id), "_level"])] = 99;
      updates[keyOf(["$gameActors", "_data", String(a.id), "_hp"])] = 9999;
      updates[keyOf(["$gameActors", "_data", String(a.id), "_mp"])] = 999;
    }
    onBulkEdit(updates);
  };

  const handleAddItem = () => {
    if (!newItemId) return;
    const path = ["$gameParty", "_items", newItemId];
    onEdit(path, newItemQty);
  };

  return (
    <div className="space-y-4">
      {/* En-tête RPG Maker */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-accent/25 bg-accent/[0.05] p-3">
        <div className="flex items-center gap-3">
          <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/20 text-accent-soft">
            <Sparkles size={18} />
          </div>
          <div>
            <h3 className="font-semibold text-sm text-fg">
              {t("editor.rpgmaker.title")}
            </h3>
            <p className="text-xs text-fg-muted">
              {t("editor.rpgmaker.subtitle")}
            </p>
          </div>
        </div>

        <div className="flex gap-2">
          <Button
            variant="glass"
            size="sm"
            onClick={handleLevel99Party}
            disabled={actorsList.length === 0}
            className="text-xs gap-1.5"
          >
            <Sparkles size={12} className="text-blue-500" />
            {t("editor.rpgmaker.btnLvl99Party")}
          </Button>
          <Button
            variant="glass"
            size="sm"
            onClick={handleMaxAllItems}
            disabled={itemsList.length === 0}
            className="text-xs gap-1.5"
          >
            <Package size={12} className="text-emerald-500" />
            {t("editor.rpgmaker.btnMaxItems")}
          </Button>
        </div>
      </div>

      {/* Onglets RPG Maker */}
      <div className="flex gap-1 border-b border-ink/10 pb-2">
        {(
          [
            { id: "party", label: t("editor.rpgmaker.tabParty"), icon: Coins },
            { id: "actors", label: `${t("editor.rpgmaker.tabActors")} (${actorsList.length})`, icon: Users },
            { id: "items", label: `${t("editor.rpgmaker.tabItems")} (${itemsList.length})`, icon: Package },
            { id: "variables", label: `${t("editor.rpgmaker.tabVariables")} (${variablesList.length})`, icon: Sliders },
            { id: "switches", label: `${t("editor.rpgmaker.tabSwitches")} (${switchesList.length})`, icon: ToggleLeft },
          ] as const
        ).map((tab) => {
          const Icon = tab.icon;
          const isActive = subTab === tab.id;
          return (
            <button
              key={tab.id}
              onClick={() => setSubTab(tab.id)}
              className={cn(
                "flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors",
                isActive
                  ? "bg-accent/20 text-fg border border-accent/30"
                  : "text-fg-muted hover:text-fg hover:bg-well"
              )}
            >
              <Icon size={14} />
              <span>{tab.label}</span>
            </button>
          );
        })}
      </div>

      {/* Contenu : Équipe & Or */}
      {subTab === "party" && (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="rounded-2xl border border-ink/10 bg-well/40 p-4 space-y-3">
            <div className="flex items-center gap-2 text-amber-500">
              <Coins size={18} />
              <h4 className="font-semibold text-sm text-fg">{t("editor.rpgmaker.goldTitle")}</h4>
            </div>

            <div className="flex items-center gap-3">
              <NumberInput
                value={goldValue}
                onChange={(n) => onEdit(goldPath, n)}
                className="h-9 w-40 text-base font-bold text-amber-500"
              />
              <span className="text-xs text-fg-muted">{t("editor.rpgmaker.goldCurrency")}</span>
            </div>

            <div className="flex flex-wrap gap-1.5 pt-1">
              <Button
                variant="glass"
                size="sm"
                onClick={() => onEdit(goldPath, goldValue + 10_000)}
                className="h-7 text-xs"
              >
                +10 000
              </Button>
              <Button
                variant="glass"
                size="sm"
                onClick={() => onEdit(goldPath, goldValue + 100_000)}
                className="h-7 text-xs"
              >
                +100 000
              </Button>
              <Button
                variant="glass"
                size="sm"
                onClick={() => onEdit(goldPath, 9_999_999)}
                className="h-7 text-xs text-amber-500 font-bold"
              >
                Max (9 999 999)
              </Button>
            </div>
          </div>

          <div className="rounded-2xl border border-ink/10 bg-well/40 p-4 space-y-3">
            <div className="flex items-center gap-2 text-blue-500">
              <TrendingUp size={18} />
              <h4 className="font-semibold text-sm text-fg">{t("editor.rpgmaker.stepsTitle")}</h4>
            </div>

            <div className="flex items-center gap-3">
              <NumberInput
                value={stepsValue}
                onChange={(n) => onEdit(stepsPath, n)}
                className="h-9 w-40 text-base font-bold text-blue-500"
              />
              <span className="text-xs text-fg-muted">{t("editor.rpgmaker.stepsCount")}</span>
            </div>
          </div>
        </div>
      )}

      {/* Contenu : Héros (Acteurs) */}
      {subTab === "actors" && (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {actorsList.length === 0 ? (
            <p className="p-6 text-sm text-fg-muted col-span-2 text-center">
              {t("editor.rpgmaker.noActors")}
            </p>
          ) : (
            actorsList.map((a) => {
              const namePath = ["$gameActors", "_data", String(a.id), "_name"];
              const lvlPath = ["$gameActors", "_data", String(a.id), "_level"];
              const hpPath = ["$gameActors", "_data", String(a.id), "_hp"];
              const mpPath = ["$gameActors", "_data", String(a.id), "_mp"];

              return (
                <div
                  key={a.id}
                  className="rounded-2xl border border-ink/10 bg-well/40 p-3.5 space-y-3"
                >
                  <div className="flex items-center justify-between">
                    <div className="flex items-center gap-2">
                      <div className="grid h-7 w-7 place-items-center rounded-lg bg-accent/15 text-accent-soft font-bold text-xs">
                        #{a.id}
                      </div>
                      <input
                        type="text"
                        value={a.name}
                        onChange={(e) => onEdit(namePath, e.target.value)}
                        className="field-input h-7 text-xs font-semibold w-36"
                      />
                    </div>

                    <Button
                      variant="glass"
                      size="sm"
                      onClick={() => {
                        onEdit(lvlPath, 99);
                        onEdit(hpPath, 9999);
                        onEdit(mpPath, 999);
                      }}
                      className="h-6 text-[11px] text-accent-soft gap-1"
                    >
                      <Sparkles size={11} /> {t("editor.rpgmaker.btnMaxHero")}
                    </Button>
                  </div>

                  <div className="grid grid-cols-3 gap-2 text-xs">
                    <div className="rounded-xl border border-ink/5 bg-well/60 p-2 space-y-1">
                      <span className="text-[10px] text-fg-faint block">{t("editor.quick.level")}</span>
                      <NumberInput
                        value={a.level}
                        onChange={(n) => onEdit(lvlPath, n)}
                        className="h-7 text-xs font-bold text-blue-500 w-full"
                      />
                    </div>

                    <div className="rounded-xl border border-ink/5 bg-well/60 p-2 space-y-1">
                      <span className="text-[10px] text-fg-faint block flex items-center gap-1 text-rose-500">
                        <Heart size={10} /> HP
                      </span>
                      <NumberInput
                        value={a.hp}
                        onChange={(n) => onEdit(hpPath, n)}
                        className="h-7 text-xs font-bold text-rose-500 w-full"
                      />
                    </div>

                    <div className="rounded-xl border border-ink/5 bg-well/60 p-2 space-y-1">
                      <span className="text-[10px] text-fg-faint block flex items-center gap-1 text-purple-500">
                        <Zap size={10} /> MP
                      </span>
                      <NumberInput
                        value={a.mp}
                        onChange={(n) => onEdit(mpPath, n)}
                        className="h-7 text-xs font-bold text-purple-500 w-full"
                      />
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </div>
      )}

      {/* Contenu : Objets & Équipements */}
      {subTab === "items" && (
        <div className="space-y-3">
          {/* Formulaire d'ajout rapide */}
          <div className="flex flex-wrap items-center gap-2 rounded-xl border border-ink/10 bg-well/40 p-2.5">
            <span className="text-xs font-medium text-fg-soft">{t("editor.rpgmaker.addItemPrompt")}</span>
            <input
              type="text"
              placeholder="ID Objet (ex: 1)"
              value={newItemId}
              onChange={(e) => setNewItemId(e.target.value)}
              className="field-input h-7 text-xs w-28"
            />
            <input
              type="number"
              placeholder="Quantité"
              value={newItemQty}
              onChange={(e) => setNewItemQty(Number(e.target.value) || 0)}
              className="field-input h-7 text-xs w-20 text-right tabular-nums"
            />
            <Button variant="primary" size="sm" onClick={handleAddItem} className="h-7 text-xs gap-1">
              <Plus size={12} /> {t("editor.addField")}
            </Button>
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2">
            {itemsList.map((item) => (
              <div
                key={item.path.join(".")}
                className="flex items-center justify-between rounded-xl border border-ink/10 bg-well/40 p-2 text-xs"
              >
                <div className="min-w-0">
                  <span className="rounded bg-accent/10 px-1 py-0.2 text-[9px] font-bold text-accent-soft uppercase">
                    {item.category}
                  </span>
                  <p className="truncate font-mono font-medium text-fg mt-0.5">#{item.id}</p>
                </div>
                <NumberInput
                  value={item.qty}
                  onChange={(n) => onEdit(item.path, n)}
                  className="h-7 w-16 text-right font-bold text-emerald-500 text-xs"
                />
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Contenu : Variables du jeu */}
      {subTab === "variables" && (
        <div className="space-y-3">
          <div className="relative max-w-sm">
            <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input
              type="text"
              placeholder={t("editor.rpgmaker.searchVarPh")}
              value={varSearch}
              onChange={(e) => setVarSearch(e.target.value)}
              className="field-input h-7 pl-8 text-xs w-full"
            />
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2 max-h-[400px] overflow-y-auto pr-1">
            {variablesList
              .filter((v) => !varSearch || String(v.id).includes(varSearch) || String(v.value).toLowerCase().includes(varSearch.toLowerCase()))
              .map((v) => (
                <div
                  key={v.id}
                  className="flex items-center justify-between rounded-xl border border-ink/10 bg-well/40 p-2 text-xs"
                >
                  <span className="font-mono text-fg-soft font-semibold">Var #{v.id}</span>
                  {typeof v.value === "number" ? (
                    <NumberInput
                      value={v.value}
                      onChange={(n) => onEdit(v.path, n)}
                      className="h-7 w-24 text-right text-xs"
                    />
                  ) : (
                    <input
                      type="text"
                      value={String(v.value ?? "")}
                      onChange={(e) => onEdit(v.path, e.target.value)}
                      className="field-input h-7 w-28 text-xs"
                    />
                  )}
                </div>
              ))}
          </div>
        </div>
      )}

      {/* Contenu : Interrupteurs (Switches) */}
      {subTab === "switches" && (
        <div className="space-y-3">
          <div className="relative max-w-sm">
            <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input
              type="text"
              placeholder={t("editor.rpgmaker.searchSwitchPh")}
              value={switchSearch}
              onChange={(e) => setSwitchSearch(e.target.value)}
              className="field-input h-7 pl-8 text-xs w-full"
            />
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2 max-h-[400px] overflow-y-auto pr-1">
            {switchesList
              .filter((s) => !switchSearch || String(s.id).includes(switchSearch))
              .map((s) => (
                <div
                  key={s.id}
                  className="flex items-center justify-between rounded-xl border border-ink/10 bg-well/40 p-2 text-xs"
                >
                  <span className="font-mono text-fg-soft font-semibold">Switch #{s.id}</span>
                  <Switch
                    checked={s.value}
                    onCheckedChange={(v) => onEdit(s.path, v)}
                  />
                </div>
              ))}
          </div>
        </div>
      )}
    </div>
  );
}
