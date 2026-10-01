import { useMemo, useState } from "react";
import {
  Coins,
  GraduationCap,
  Swords,
  Package,
  Flag,
  Sparkles,
  Zap,
  RotateCcw,
  Search,
  CheckCircle2,
  TrendingUp,
  ShieldAlert,
} from "lucide-react";
import type { Field } from "@/lib/api";
import { cn } from "@/lib/utils";
import { useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { NumberInput } from "@/components/editor/FieldRow";

export type QuickCategory = "money" | "level" | "stats" | "items" | "flags";

const MONEY_REGEX = /gold|money|cash|coin|credit|argent|gem|souls|caps|currency|fund|rupee|\bor\b|wealth|token|diamond/i;
const LEVEL_REGEX = /level|lvl|niveau|exp\b|xp\b|skill|rank|ap\b|sp\b|grade|talent|mastery|chapter|chapitre|stage|world|monde|puzzle|room|checkpoint|stars|score|step|inversion/i;
const STATS_REGEX = /\bhp\b|\bmp\b|\bsp\b|health|stamina|mana|attack|\batk\b|defense|\bdef\b|strength|\bstr\b|agility|\bagi\b|vitality|\bvit\b|dexterity|\bdex\b|intelligence|\bint\b|wisdom|luck|\bluk\b|vie|magie|force|speed|armor|shield|power/i;
const ITEMS_REGEX = /item|inventory|inv|bag|material|resource|potion|qty|quantity|amount|weapon|equip|consumable|stock|slot/i;
const FLAGS_REGEX = /switch|flag|unlock|achievement|clear|complete|discovered|enabled|active|interrupteur|debloque|unlocked|quest|mission|trophy|solved|beaten|finish|done|won|passed/i;

const keyOf = (path: string[]) => JSON.stringify(path);

export function classifyField(f: Field): QuickCategory | null {
  const last = (f.path[f.path.length - 1] ?? "").toLowerCase();
  const full = f.path.join(".").toLowerCase();

  if (f.kind === "boolean") {
    if (FLAGS_REGEX.test(last) || FLAGS_REGEX.test(full)) return "flags";
    return "flags";
  }

  if (f.kind === "string") {
    const s = String(f.value).toLowerCase();
    if (s === "true" || s === "false") {
      return "flags";
    }
  }

  if (f.kind === "number") {
    if (MONEY_REGEX.test(last) || MONEY_REGEX.test(full)) return "money";
    if (LEVEL_REGEX.test(last) || LEVEL_REGEX.test(full)) return "level";
    if (STATS_REGEX.test(last) || STATS_REGEX.test(full)) return "stats";
    if (ITEMS_REGEX.test(last) || ITEMS_REGEX.test(full)) return "items";
    if (FLAGS_REGEX.test(last) || FLAGS_REGEX.test(full)) return "flags";
  }

  return null;
}

interface QuickFieldEditorProps {
  fields: Field[];
  edits: Record<string, unknown>;
  onEdit: (path: string[], value: unknown) => void;
  onBulkEdit: (updates: Record<string, unknown>) => void;
  onSwitchToFields?: () => void;
}

export function QuickFieldEditor({
  fields,
  edits,
  onEdit,
  onBulkEdit,
  onSwitchToFields,
}: QuickFieldEditorProps) {
  const { t } = useI18n();
  const [activeCategory, setActiveCategory] = useState<QuickCategory>("money");
  const [categorySearch, setCategorySearch] = useState("");

  const categorized = useMemo(() => {
    const map: Record<QuickCategory, Field[]> = {
      money: [],
      level: [],
      stats: [],
      items: [],
      flags: [],
    };

    for (const f of fields) {
      const cat = classifyField(f);
      if (cat) {
        map[cat].push(f);
      }
    }

    return map;
  }, [fields]);

  const totalQuickFields = Object.values(categorized).reduce((acc, curr) => acc + curr.length, 0);

  if (totalQuickFields === 0) {
    return (
      <div className="space-y-4">
        <div className="rounded-2xl border border-dashed border-accent/30 bg-accent/[0.04] p-8 text-center">
          <div className="mx-auto mb-3 grid h-12 w-12 place-items-center rounded-2xl bg-accent/15 text-accent-soft">
            <Sparkles size={24} />
          </div>
          <h4 className="font-semibold text-base text-fg">
            {t("editor.quick.emptyPuzzleTitle")}
          </h4>
          <p className="mx-auto mt-2 max-w-md text-xs text-fg-muted leading-relaxed">
            {t("editor.quick.emptyPuzzle")}
          </p>
          {onSwitchToFields && (
            <Button variant="primary" size="sm" onClick={onSwitchToFields} className="mt-4 gap-1.5">
              <span>{t("editor.quick.goToFields")}</span>
            </Button>
          )}
        </div>
      </div>
    );
  }

  const categoriesConfig: {
    id: QuickCategory;
    label: string;
    icon: typeof Coins;
    color: string;
    bg: string;
    border: string;
    description: string;
  }[] = [
    {
      id: "money",
      label: t("editor.quick.money"),
      icon: Coins,
      color: "text-amber-500 dark:text-amber-400",
      bg: "bg-amber-500/10",
      border: "border-amber-500/30",
      description: t("editor.quick.moneyDesc"),
    },
    {
      id: "level",
      label: t("editor.quick.level"),
      icon: GraduationCap,
      color: "text-blue-500 dark:text-blue-400",
      bg: "bg-blue-500/10",
      border: "border-blue-500/30",
      description: t("editor.quick.levelDesc"),
    },
    {
      id: "stats",
      label: t("editor.quick.stats"),
      icon: Swords,
      color: "text-rose-500 dark:text-rose-400",
      bg: "bg-rose-500/10",
      border: "border-rose-500/30",
      description: t("editor.quick.statsDesc"),
    },
    {
      id: "items",
      label: t("editor.quick.items"),
      icon: Package,
      color: "text-emerald-500 dark:text-emerald-400",
      bg: "bg-emerald-500/10",
      border: "border-emerald-500/30",
      description: t("editor.quick.itemsDesc"),
    },
    {
      id: "flags",
      label: t("editor.quick.flags"),
      icon: Flag,
      color: "text-purple-500 dark:text-purple-400",
      bg: "bg-purple-500/10",
      border: "border-purple-500/30",
      description: t("editor.quick.flagsDesc"),
    },
  ];

  const currentCategoryFields = categorized[activeCategory] || [];
  const filteredCategoryFields = useMemo(() => {
    const q = categorySearch.trim().toLowerCase();
    if (!q) return currentCategoryFields;
    return currentCategoryFields.filter(
      (f) =>
        f.path.join(" ").toLowerCase().includes(q) ||
        String(edits[keyOf(f.path)] ?? f.value).toLowerCase().includes(q)
    );
  }, [currentCategoryFields, categorySearch, edits]);

  // Actions groupées par catégorie
  const handleBoostCategory = (type: string) => {
    const updates: Record<string, unknown> = {};
    for (const f of filteredCategoryFields) {
      const k = keyOf(f.path);
      const curr = edits[k] !== undefined ? edits[k] : f.value;

      if (f.kind === "number") {
        const val = Number(curr) || 0;
        if (type === "add10k") updates[k] = val + 10_000;
        else if (type === "add100k") updates[k] = val + 100_000;
        else if (type === "maxMoney") updates[k] = 999_999;
        else if (type === "infiniteMoney") updates[k] = 99_999_999;
        else if (type === "lvl99") updates[k] = 99;
        else if (type === "maxXP") updates[k] = 9_999_999;
        else if (type === "statsDouble") updates[k] = val * 2;
        else if (type === "statsPlus50") updates[k] = val + 50;
        else if (type === "items99") updates[k] = 99;
        else if (type === "items999") updates[k] = 999;
      } else if (f.kind === "boolean") {
        if (type === "allTrue") updates[k] = true;
        else if (type === "allFalse") updates[k] = false;
      }
    }
    onBulkEdit(updates);
  };

  const activeConf = categoriesConfig.find((c) => c.id === activeCategory)!;
  const ActiveIcon = activeConf.icon;

  return (
    <div className="space-y-4">
      {/* En-tête explicatif */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-accent/20 bg-accent/[0.04] p-3 text-xs">
        <div className="flex items-center gap-2.5">
          <div className="grid h-8 w-8 place-items-center rounded-xl bg-accent/15 text-accent-soft">
            <Zap size={17} />
          </div>
          <div>
            <h3 className="font-semibold text-fg">
              {t("editor.quick.title")}
            </h3>
            <p className="text-fg-muted">
              {t("editor.quick.subtitle", { count: totalQuickFields })}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <span className="text-[11px] font-medium text-fg-soft">
            {t("editor.quick.foundCount", { count: totalQuickFields })}
          </span>
        </div>
      </div>

      {/* Sélecteur de catégorie (Pills horizontaux) */}
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 md:grid-cols-5">
        {categoriesConfig.map((c) => {
          const Icon = c.icon;
          const count = categorized[c.id].length;
          const isActive = activeCategory === c.id;

          // Nombre de champs modifiés dans cette catégorie
          const modifiedCount = categorized[c.id].filter((f) => {
            const k = keyOf(f.path);
            return k in edits && edits[k] !== f.value;
          }).length;

          return (
            <button
              key={c.id}
              onClick={() => {
                setActiveCategory(c.id);
                setCategorySearch("");
              }}
              className={cn(
                "group relative flex flex-col items-start gap-1 rounded-xl border p-2.5 text-left transition-all",
                isActive
                  ? cn(c.border, c.bg, "shadow-sm ring-1 ring-accent/30")
                  : "border-ink/10 bg-well/40 hover:bg-well/80 hover:border-ink/20"
              )}
            >
              <div className="flex w-full items-center justify-between">
                <div
                  className={cn(
                    "grid h-6 w-6 place-items-center rounded-lg transition-transform group-hover:scale-110",
                    c.bg,
                    c.color
                  )}
                >
                  <Icon size={14} />
                </div>
                <span
                  className={cn(
                    "rounded-full px-1.5 py-0.2 text-[10px] font-bold tabular-nums",
                    count > 0 ? "bg-ink/10 text-fg" : "text-fg-faint"
                  )}
                >
                  {count}
                </span>
              </div>
              <span className="font-medium text-xs text-fg">{c.label}</span>
              {modifiedCount > 0 && (
                <span className="text-[10px] font-semibold text-accent-soft">
                  {t("editor.quick.modifiedPill", { count: modifiedCount })}
                </span>
              )}
            </button>
          );
        })}
      </div>

      {/* Contenu de la catégorie active */}
      <div className="rounded-2xl border border-ink/10 bg-well/30 p-3">
        {/* Barre d'actions rapides et recherche */}
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2 border-b border-ink/10 pb-3">
          <div className="flex items-center gap-2">
            <div className={cn("grid h-7 w-7 place-items-center rounded-lg", activeConf.bg, activeConf.color)}>
              <ActiveIcon size={15} />
            </div>
            <div>
              <h4 className="font-semibold text-sm text-fg">{activeConf.label}</h4>
              <p className="text-[11px] text-fg-faint">{activeConf.description}</p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {/* Boosters spécifiques selon la catégorie */}
            {activeCategory === "money" && (
              <>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("add10k")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <TrendingUp size={12} className="text-amber-500" /> +10k
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("add100k")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <TrendingUp size={12} className="text-amber-500" /> +100k
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("maxMoney")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Sparkles size={12} className="text-amber-500" /> {t("editor.quick.btnMax")} (999k)
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("infiniteMoney")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Zap size={12} className="text-amber-500" /> 99M
                </Button>
              </>
            )}

            {activeCategory === "level" && (
              <>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("lvl99")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Sparkles size={12} className="text-blue-500" /> {t("editor.quick.btnLvl99")}
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("maxXP")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <TrendingUp size={12} className="text-blue-500" /> {t("editor.quick.btnMaxXP")}
                </Button>
              </>
            )}

            {activeCategory === "stats" && (
              <>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("statsDouble")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Zap size={12} className="text-rose-500" /> x2 {t("editor.quick.btnStats")}
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("statsPlus50")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <TrendingUp size={12} className="text-rose-500" /> +50 {t("editor.quick.btnStats")}
                </Button>
              </>
            )}

            {activeCategory === "items" && (
              <>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("items99")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Sparkles size={12} className="text-emerald-500" /> x99 {t("editor.quick.btnAllItems")}
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("items999")}
                  className="h-7 text-xs gap-1"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <Sparkles size={12} className="text-emerald-500" /> x999 {t("editor.quick.btnAllItems")}
                </Button>
              </>
            )}

            {activeCategory === "flags" && (
              <>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("allTrue")}
                  className="h-7 text-xs gap-1 text-emerald-600 dark:text-emerald-400"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <CheckCircle2 size={12} /> {t("editor.quick.btnUnlockAll")}
                </Button>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => handleBoostCategory("allFalse")}
                  className="h-7 text-xs gap-1 text-fg-muted"
                  disabled={filteredCategoryFields.length === 0}
                >
                  <RotateCcw size={12} /> {t("editor.quick.btnLockAll")}
                </Button>
              </>
            )}
          </div>
        </div>

        {/* Barre de filtre local */}
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="relative flex-1 max-w-sm">
            <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input
              type="text"
              placeholder={t("editor.quick.searchInCategory", { name: activeConf.label })}
              value={categorySearch}
              onChange={(e) => setCategorySearch(e.target.value)}
              className="field-input h-7 pl-8 text-xs w-full"
            />
          </div>
          <span className="text-[11px] text-fg-faint">
            {t("editor.quick.shownCount", { count: filteredCategoryFields.length })}
          </span>
        </div>

        {/* Liste des champs */}
        {filteredCategoryFields.length === 0 ? (
          <div className="rounded-xl border border-dashed border-ink/10 p-8 text-center">
            <ShieldAlert size={24} className="mx-auto mb-2 text-fg-faint" />
            <p className="font-medium text-sm text-fg-soft">
              {categorySearch ? t("editor.quick.noSearchMatch") : t("editor.quick.noCategoryFields", { category: activeConf.label })}
            </p>
            <p className="mt-1 text-xs text-fg-faint max-w-md mx-auto">
              {t("editor.quick.noCategoryFieldsHint")}
            </p>
            {onSwitchToFields && (
              <Button variant="glass" size="sm" onClick={onSwitchToFields} className="mt-3 gap-1.5 text-xs">
                <span>{t("editor.quick.goToFields")}</span>
              </Button>
            )}
          </div>
        ) : (
          <div className="divide-y divide-ink/5 overflow-hidden rounded-xl border border-ink/10 bg-well/40">
            {filteredCategoryFields.map((f) => {
              const k = keyOf(f.path);
              const isModified = k in edits && edits[k] !== f.value;
              const currentValue = isModified ? edits[k] : f.value;
              const label = f.path[f.path.length - 1] || f.path.join(" › ");
              const parentPath = f.path.slice(0, -1).join(" › ");

              return (
                <div
                  key={k}
                  className={cn(
                    "grid grid-cols-[1fr_minmax(140px,260px)_32px] items-center gap-3 px-3 py-2 transition-colors",
                    isModified ? "bg-accent/[0.07]" : "hover:bg-ink/[0.02]"
                  )}
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      {isModified && (
                        <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent-soft" />
                      )}
                      <span className="truncate font-medium text-sm text-fg" title={f.path.join(" › ")}>
                        {label}
                      </span>
                    </div>
                    {parentPath && (
                      <p className="truncate text-[10px] text-fg-faint" title={parentPath}>
                        {parentPath}
                      </p>
                    )}
                  </div>

                  <div className="flex items-center justify-end gap-1.5">
                    {f.kind === "boolean" ? (
                      <Switch
                        checked={currentValue === true}
                        onCheckedChange={(v) => onEdit(f.path, v)}
                        aria-label={label}
                      />
                    ) : f.kind === "number" ? (
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => onEdit(f.path, Math.max(0, (Number(currentValue) || 0) - 1))}
                          className="h-6 w-6 rounded border border-ink/10 bg-well text-xs font-bold text-fg-muted hover:bg-ink/5"
                          title="-1"
                        >
                          -
                        </button>
                        <NumberInput
                          value={Number(currentValue) || 0}
                          onChange={(n) => onEdit(f.path, n)}
                          className="h-7 w-24 text-xs font-semibold"
                        />
                        <button
                          type="button"
                          onClick={() => onEdit(f.path, (Number(currentValue) || 0) + 1)}
                          className="h-6 w-6 rounded border border-ink/10 bg-well text-xs font-bold text-fg-muted hover:bg-ink/5"
                          title="+1"
                        >
                          +
                        </button>
                        {activeCategory === "money" && (
                          <button
                            type="button"
                            onClick={() => onEdit(f.path, (Number(currentValue) || 0) + 10_000)}
                            className="rounded border border-ink/10 px-1 py-0.5 text-[9px] font-bold text-amber-500 hover:bg-amber-500/10"
                            title="+10k"
                          >
                            +10k
                          </button>
                        )}
                        {activeCategory === "items" && (
                          <button
                            type="button"
                            onClick={() => onEdit(f.path, 99)}
                            className="rounded border border-ink/10 px-1 py-0.5 text-[9px] font-bold text-emerald-500 hover:bg-emerald-500/10"
                            title="x99"
                          >
                            99
                          </button>
                        )}
                      </div>
                    ) : (
                      <input
                        type="text"
                        className="field-input h-7 text-xs w-full"
                        value={String(currentValue ?? "")}
                        onChange={(e) => onEdit(f.path, e.target.value)}
                      />
                    )}
                  </div>

                  <div className="flex justify-end">
                    {isModified && (
                      <button
                        type="button"
                        onClick={() => onEdit(f.path, f.value)}
                        className="rounded p-1 text-fg-muted hover:bg-ink/5 hover:text-fg"
                        title={t("field.reset")}
                      >
                        <RotateCcw size={13} />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
