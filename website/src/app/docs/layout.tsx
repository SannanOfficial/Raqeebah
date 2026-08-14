import Column from "@/components/Column";
import SiteFooter from "@/components/SiteFooter";
import SiteHeader from "@/components/SiteHeader";

/**
 * The chrome only. The two-column grid and the sidebar belong to `DocsPage`,
 * which each page renders, because a layout cannot know which page is inside
 * it and the nav has to mark the current one.
 */
export default function DocsLayout({ children }: LayoutProps<"/docs">) {
  return (
    <div className="min-h-screen">
      <Column>
        <SiteHeader />
        {children}
        <SiteFooter />
      </Column>
    </div>
  );
}
