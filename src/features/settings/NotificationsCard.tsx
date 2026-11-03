import { Info } from "lucide-react";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast-store";
import {
  useLaunchAtLogin,
  useNotificationSettings,
  useNotificationsFromApp,
  useSetNotificationSettings,
} from "./queries";

/** Notifications, and starting DevSpace in the menu bar at login. */
export function NotificationsCard() {
  const settings = useNotificationSettings();
  const save = useSetNotificationSettings();
  const fromApp = useNotificationsFromApp();
  const login = useLaunchAtLogin();

  return (
    <Card>
      <CardHeader>
        <CardTitle>Notifications and menu bar</CardTitle>
        <CardDescription>
          Runs notify when they end, even with DevSpace closed. Closing the window keeps DevSpace in
          the menu bar; Quit from there exits.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-5">
        {settings.isPending ? (
          <Skeleton className="h-10 w-full" />
        ) : settings.data ? (
          <Row
            label="Notify when a run fails"
            hint={
              settings.data.successTools.length > 0
                ? `Successful runs notify for ${settings.data.successTools.length} ${settings.data.successTools.length === 1 ? "tool" : "tools"}; turn that on with the bell on a tool's page.`
                : "Turn on notifications for successful runs with the bell on a tool's page."
            }
            checked={settings.data.failures}
            onChange={(failures) =>
              settings.data &&
              save.mutate(
                { ...settings.data, failures },
                {
                  onError: (err) =>
                    toast("Couldn't save", { description: err.message, variant: "error" }),
                },
              )
            }
          />
        ) : null}
        <Row
          label="Open at login"
          hint="Starts DevSpace in the menu bar, without its window, when you log in."
          checked={login.data ?? false}
          disabled={login.isPending || login.set.isPending}
          onChange={(on) =>
            login.set.mutate(on, {
              onError: (err) =>
                toast("Couldn't change it", { description: err.message, variant: "error" }),
            })
          }
        />
        {fromApp.data === false && (
          <p className="flex items-start gap-2 text-xs text-fg-muted">
            <Info className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
            This development build isn't an app bundle, so notifications come from Script Editor and
            clicking one doesn't open the run. The built DevSpace.app sends them as itself.
          </p>
        )}
      </CardContent>
    </Card>
  );
}

function Row({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label className="flex items-start gap-3">
      <Switch checked={checked} disabled={disabled} onCheckedChange={onChange} className="mt-0.5" />
      <span className="flex flex-col gap-0.5">
        <span className="text-sm font-medium text-fg">{label}</span>
        <span className="text-xs text-fg-muted">{hint}</span>
      </span>
    </label>
  );
}
