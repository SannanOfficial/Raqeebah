/**
 * Chrome only — deliberately no authentication check.
 *
 * A layout does not re-render on navigation between its own routes, so a check
 * here would run once and then be skipped for every subsequent route change.
 * It also cannot stop the page beneath it rendering. The gate lives in the API
 * client, which every read passes through.
 */
export default function AppLayout({ children }: LayoutProps<"/">) {
  return <div className="flex min-h-dvh flex-col">{children}</div>;
}
