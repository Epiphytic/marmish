# An inventory addition or graph edit requires an explicit boundary review.
$scope[0] as $boundary | $suite[0].cases as $cases |
($cases | map({key:.id, value:.}) | from_entries) as $by_id |
([$boundary.witnesses[][]] | unique) as $claimed |
([$frontend[0].nodes[].id, $worker[0].nodes[].id] | sort) as $available |
([$boundary.graphs[].otherNodes[]] | sort) as $outside |
(
  ($available == (($outside + $claimed) | sort))
  and all($boundary.witnesses | to_entries[];
          . as $w | ($by_id[$w.key] != null and (($w.value - $by_id[$w.key].covers) | length == 0)))
  and all($cases[]; . as $case |
          (($case.covers - $contract[0].roles[$case.role]) | length == 0))
  and all($inventory[0].frontendRoutes[] | select(.variant != "Remote"); .selector as $cmd |
    all("marmish", "marmishd"; . as $exe | ("urn:marmish:full:case:" + $exe + ":") as $base |
      ($by_id[$base + "help-" + $cmd].axes.help | sort) == ["--help","-h"]
      and $by_id[$base + "help-topic-" + $cmd] != null
      and $by_id[$base + "invalid-option-" + $cmd] != null))
) or error("local artifact scope, route inventory, and graph declarations disagree")
