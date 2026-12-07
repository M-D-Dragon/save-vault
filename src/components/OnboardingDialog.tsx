import { useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  CheckCircle2,
  FolderSearch,
  KeyRound,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { APP_VERSION } from "@/lib/updater";
import { useI18n, type TKey } from "@/lib/i18n";
import { cn } from "@/lib/utils";

interface OnboardingDialogProps {
  open: boolean;
  onClose: () => void;
}

const STEPS: {
  icon: typeof FolderSearch;
  titleKey: TKey;
  descKey: TKey;
  accent: string;
}[] = [
  {
    icon: FolderSearch,
    titleKey: "onboarding.step1Title",
    descKey: "onboarding.step1Desc",
    accent: "from-sky-500/20 to-indigo-500/20 text-sky-400 border-sky-400/30",
  },
  {
    icon: ShieldCheck,
    titleKey: "onboarding.step2Title",
    descKey: "onboarding.step2Desc",
    accent: "from-emerald-500/20 to-teal-500/20 text-emerald-400 border-emerald-400/30",
  },
  {
    icon: KeyRound,
    titleKey: "onboarding.step3Title",
    descKey: "onboarding.step3Desc",
    accent: "from-violet-500/20 to-fuchsia-500/20 text-violet-400 border-violet-400/30",
  },
  {
    icon: Sparkles,
    titleKey: "onboarding.step4Title",
    descKey: "onboarding.step4Desc",
    accent: "from-amber-500/20 to-orange-500/20 text-amber-400 border-amber-400/30",
  },
];

export function OnboardingDialog({ open, onClose }: OnboardingDialogProps) {
  const { t } = useI18n();
  const [step, setStep] = useState(0);
  const current = STEPS[step];
  const Icon = current.icon;
  const isLast = step === STEPS.length - 1;

  const handleClose = () => {
    setStep(0);
    onClose();
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        if (!v) handleClose();
      }}
      title={t("onboarding.title")}
      description={t("onboarding.subtitle")}
      className="w-[min(600px,94vw)]"
    >
      <div className="space-y-5">
        {/* Progress bar */}
        <div className="flex items-center justify-between gap-2">
          <div className="flex flex-1 gap-1.5">
            {STEPS.map((_, i) => (
              <button
                key={i}
                type="button"
                onClick={() => setStep(i)}
                aria-label={t("onboarding.stepOf", { step: i + 1, total: STEPS.length })}
                className={cn(
                  "h-1.5 flex-1 rounded-full transition-all cursor-pointer",
                  i <= step ? "bg-accent" : "bg-ink/10 hover:bg-ink/20",
                )}
              />
            ))}
          </div>
          <span className="shrink-0 rounded-full border border-accent/30 bg-accent/10 px-2.5 py-0.5 text-[11px] font-semibold text-accent-soft">
            v{APP_VERSION} LTS
          </span>
        </div>

        {/* Active card */}
        <div className="rounded-2xl border border-ink/10 bg-well/60 p-5 space-y-4">
          <div className="flex items-center gap-3.5">
            <div className={cn("grid h-12 w-12 shrink-0 place-items-center rounded-2xl border bg-gradient-to-br", current.accent)}>
              <Icon size={22} />
            </div>
            <div>
              <p className="text-[11px] font-semibold uppercase tracking-wider text-fg-faint">
                {t("onboarding.stepOf", { step: step + 1, total: STEPS.length })}
              </p>
              <h3 className="font-display text-base font-semibold text-fg">{t(current.titleKey)}</h3>
            </div>
          </div>

          <p className="text-sm leading-relaxed text-fg-soft">{t(current.descKey)}</p>
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between gap-2 pt-1">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setStep((s) => Math.max(0, s - 1))}
            disabled={step === 0}
          >
            <ArrowLeft size={14} />
            <span>{t("onboarding.prev")}</span>
          </Button>

          {!isLast ? (
            <Button variant="primary" size="sm" onClick={() => setStep((s) => Math.min(STEPS.length - 1, s + 1))}>
              <span>{t("onboarding.next")}</span>
              <ArrowRight size={14} />
            </Button>
          ) : (
            <Button variant="primary" size="sm" onClick={handleClose}>
              <CheckCircle2 size={14} />
              <span>{t("onboarding.finish")}</span>
            </Button>
          )}
        </div>
      </div>
    </Dialog>
  );
}
